// SPDX-License-Identifier: MIT
//! The RichEdit side: a control for reading or typing, loading RTF, keeping pictures, finding the address of a link.

use lbf_ui::{Ctl, Win};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

/// A RichEdit for typing (created on demand: msftedit.dll is only loaded when composing or reading).
pub fn rich_edit(w: Win, id: u16, readonly: bool) -> Ctl {
    use windows::Win32::UI::WindowsAndMessaging::{WS_TABSTOP, WS_VSCROLL};
    // SAFETY: loading a system DLL that registers RICHEDIT50W.
    unsafe {
        let _ = windows::Win32::System::LibraryLoader::LoadLibraryW(windows::core::w!("msftedit.dll"));
    }
    // ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL (+ ES_READONLY or ES_WANTRETURN)
    let style = WS_VSCROLL.0 | WS_TABSTOP.0 | 0x4 | 0x40 | 0x100 | if readonly { 0x800 } else { 0x1000 };
    let c = Ctl::raw(w, "RICHEDIT50W", "", style, 0x200, id);
    let pal = lbf_ui::theme::palette();
    // SAFETY: messages to our own control.
    unsafe {
        use windows::Win32::UI::Controls::RichEdit::*;
        SendMessageW(c.0, EM_SETBKGNDCOLOR, Some(WPARAM(0)), Some(LPARAM(pal.ctl_bg.0 as isize)));
        let mut cf = CHARFORMAT2W::default();
        cf.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
        cf.Base.dwMask = CFM_COLOR | CFM_FACE | CFM_SIZE;
        cf.Base.crTextColor = pal.fg;
        cf.Base.yHeight = 210; // 10.5 pt
        let face: Vec<u16> = "Segoe UI".encode_utf16().collect();
        cf.Base.szFaceName[..face.len()].copy_from_slice(&face);
        SendMessageW(c.0, EM_SETCHARFORMAT, Some(WPARAM(SCF_ALL as usize)), Some(LPARAM(&cf as *const _ as isize)));
        SendMessageW(c.0, EM_AUTOURLDETECT, Some(WPARAM(1)), Some(LPARAM(0)));
        SendMessageW(c.0, EM_SETEVENTMASK, Some(WPARAM(0)), Some(LPARAM((ENM_LINK | ENM_CHANGE) as isize)));
    }
    c
}

/// Loads RTF into a RichEdit (EM_STREAMIN keeps all formatting and pictures).
pub fn set_rtf(rich: &Ctl, rtf: &str) {
    use windows::Win32::UI::Controls::EM_SETREADONLY;
    use windows::Win32::UI::Controls::RichEdit::{EDITSTREAM, EM_STREAMIN, SF_RTF};
    use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetWindowLongW};
    struct Src<'a> {
        data: &'a [u8],
        pos: usize,
    }
    unsafe extern "system" fn cb(cookie: usize, buf: *mut u8, cb: i32, pcb: *mut i32) -> u32 {
        // SAFETY: cookie is our Src; buf has room for cb bytes.
        unsafe {
            let s = &mut *(cookie as *mut Src);
            let n = (cb as usize).min(s.data.len() - s.pos);
            std::ptr::copy_nonoverlapping(s.data.as_ptr().add(s.pos), buf, n);
            s.pos += n;
            *pcb = n as i32;
        }
        0
    }
    let mut src = Src { data: rtf.as_bytes(), pos: 0 };
    let mut es = EDITSTREAM { dwCookie: &mut src as *mut _ as usize, dwError: 0, pfnCallback: Some(cb) };
    // SAFETY: messages to our own control; the stream lives for the call.
    unsafe {
        // A read-only RichEdit refuses embedded objects (pictures): writable just while loading.
        let readonly = GetWindowLongW(rich.0, GWL_STYLE) as u32 & 0x800 != 0;
        if readonly {
            SendMessageW(rich.0, EM_SETREADONLY, Some(WPARAM(0)), None);
        }
        SendMessageW(rich.0, EM_STREAMIN, Some(WPARAM(SF_RTF as usize)), Some(LPARAM(&mut es as *mut _ as isize)));
        if readonly {
            SendMessageW(rich.0, EM_SETREADONLY, Some(WPARAM(1)), None);
        }
    }
}

/// The URL of a link the user pointed at in the reading pane.
pub fn link_url(rich: windows::Win32::Foundation::HWND, min: i32, max: i32) -> Option<String> {
    use windows::Win32::UI::Controls::RichEdit::{EM_GETOLEINTERFACE, ITextDocument2};
    use windows::core::Interface;
    let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: EM_GETOLEINTERFACE hands out an AddRef'd IRichEditOle; from_raw takes that reference.
    unsafe {
        SendMessageW(rich, EM_GETOLEINTERFACE, Some(WPARAM(0)), Some(LPARAM(&mut p as *mut _ as isize)));
        if p.is_null() {
            return None;
        }
        let unk = windows::core::IUnknown::from_raw(p);
        let doc: ITextDocument2 = unk.cast().ok()?;
        let r = doc.Range2(min, max).ok()?;
        let u = String::from_utf16_lossy(&r.GetURL().ok()?);
        let u = u.trim_matches('"').trim().to_string();
        if !u.is_empty() {
            return Some(u);
        }
        // An address the control detected by itself: the text is the URL.
        let t = String::from_utf16_lossy(&r.GetText2(0).ok()?);
        Some(t.trim().to_string())
    }
}

/// Lets RichEdit keep pictures: RTF `\pict` groups become embedded objects, and RichEdit drops them unless its
/// container hands out storage for them. Everything else is refused (no in-place editing, drag-out or menus).
#[windows::core::implement(windows::Win32::UI::Controls::RichEdit::IRichEditOleCallback)]
struct PictureHost;

#[allow(non_snake_case)]
impl windows::Win32::UI::Controls::RichEdit::IRichEditOleCallback_Impl for PictureHost_Impl {
    fn GetNewStorage(&self) -> windows::core::Result<windows::Win32::System::Com::StructuredStorage::IStorage> {
        use windows::Win32::System::Com::StructuredStorage::{CreateILockBytesOnHGlobal, StgCreateDocfileOnILockBytes};
        use windows::Win32::System::Com::{STGM_CREATE, STGM_READWRITE, STGM_SHARE_EXCLUSIVE};
        // SAFETY: an in-memory storage owned by the returned interface.
        unsafe {
            let bytes = CreateILockBytesOnHGlobal(None, true)?;
            StgCreateDocfileOnILockBytes(&bytes, STGM_SHARE_EXCLUSIVE | STGM_CREATE | STGM_READWRITE, 0)
        }
    }
    fn GetInPlaceContext(
        &self,
        _f: windows::core::OutRef<windows::Win32::System::Ole::IOleInPlaceFrame>,
        _d: windows::core::OutRef<windows::Win32::System::Ole::IOleInPlaceUIWindow>,
        _i: *mut windows::Win32::System::Ole::OLEINPLACEFRAMEINFO,
    ) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn ShowContainerUI(&self, _s: windows::core::BOOL) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn QueryInsertObject(
        &self,
        _c: *mut windows::core::GUID,
        _s: windows::core::Ref<windows::Win32::System::Com::StructuredStorage::IStorage>,
        _cp: i32,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn DeleteObject(&self, _o: windows::core::Ref<windows::Win32::System::Ole::IOleObject>) -> windows::core::Result<()> {
        Ok(())
    }
    fn QueryAcceptData(
        &self,
        _d: windows::core::Ref<windows::Win32::System::Com::IDataObject>,
        _f: *mut u16,
        _r: windows::Win32::System::SystemServices::RECO_FLAGS,
        _really: windows::core::BOOL,
        _m: windows::Win32::Foundation::HGLOBAL,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn ContextSensitiveHelp(&self, _e: windows::core::BOOL) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn GetClipboardData(
        &self,
        _c: *mut windows::Win32::UI::Controls::RichEdit::CHARRANGE,
        _r: u32,
        _o: windows::core::OutRef<windows::Win32::System::Com::IDataObject>,
    ) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn GetDragDropEffect(
        &self,
        _d: windows::core::BOOL,
        _k: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        e: *mut windows::Win32::System::Ole::DROPEFFECT,
    ) -> windows::core::Result<()> {
        if !e.is_null() {
            // SAFETY: RichEdit passes a valid pointer when it asks.
            unsafe { *e = windows::Win32::System::Ole::DROPEFFECT_NONE };
        }
        Ok(())
    }
    fn GetContextMenu(
        &self,
        _t: windows::Win32::UI::Controls::RichEdit::RICH_EDIT_GET_CONTEXT_MENU_SEL_TYPE,
        _o: windows::core::Ref<windows::Win32::System::Ole::IOleObject>,
        _c: *mut windows::Win32::UI::Controls::RichEdit::CHARRANGE,
        _m: *mut windows::Win32::UI::WindowsAndMessaging::HMENU,
    ) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
}

/// Gives a RichEdit the picture host (it keeps its own reference).
pub fn allow_pictures(rich: &Ctl) {
    use windows::core::Interface;
    let cb: windows::Win32::UI::Controls::RichEdit::IRichEditOleCallback = PictureHost.into();
    // SAFETY: EM_SETOLECALLBACK AddRefs the interface; ours is released when `cb` drops.
    unsafe {
        SendMessageW(rich.0, windows::Win32::UI::Controls::RichEdit::EM_SETOLECALLBACK, Some(WPARAM(0)), Some(LPARAM(cb.as_raw() as isize)));
    }
}
