// SPDX-License-Identifier: MIT
//! Use from a tool's `build.rs`:
//!
//! ```ignore
//! fn main() {
//!     lbf_build::Resources { product: "LBF Hash", description: "Checksum tool", icon: Some("res/app.ico"), ..Default::default() }.compile();
//! }
//! ```
//!
//! Embeds a manifest with Common Controls v6, Per-Monitor-V2 DPI awareness,
//! long paths, the UTF-8 code page and the segment heap (lower memory use on
//! Windows 10 2004+), plus the icon and version information.

/// Resources for one executable or DLL.
#[derive(Debug, Clone)]
pub struct Resources<'a> {
    pub product: &'a str,
    pub description: &'a str,
    /// Path to an `.ico`, relative to the crate root.
    pub icon: Option<&'a str>,
    /// Embed the application manifest (false for DLLs).
    pub manifest: bool,
}

impl Default for Resources<'_> {
    fn default() -> Self {
        Resources { product: "LBF Tools", description: "", icon: None, manifest: true }
    }
}

/// The application manifest shared by all LBF executables.
pub fn manifest_xml(name: &str, version: &str) -> String {
    let v = format!("{}.0", version.split(['-', '+']).next().unwrap_or("0.1.0"));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="LBF.Tools.{name}" version="{v}" processorArchitecture="*"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
      <maxversiontested Id="10.0.26100.0"/>
    </application>
  </compatibility>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
      <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
    </windowsSettings>
  </application>
</assembly>
"#
    )
}

impl Resources<'_> {
    /// Compiles and links the resources. No-op when not targeting Windows.
    pub fn compile(&self) {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
            return;
        }
        let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
        let name = std::env::var("CARGO_PKG_NAME").unwrap_or_else(|_| "tool".into());
        let mut res = winresource::WindowsResource::new();
        if self.manifest {
            res.set_manifest(&manifest_xml(&name, &version));
        }
        if let Some(icon) = self.icon {
            res.set_icon(icon);
            println!("cargo:rerun-if-changed={icon}");
        }
        res.set("ProductName", self.product);
        res.set("FileDescription", if self.description.is_empty() { self.product } else { self.description });
        res.set("CompanyName", "LBF Tools");
        res.set("LegalCopyright", "MIT License — LBF Tools contributors");
        res.set_language(0x0409);
        if let Err(e) = res.compile() {
            println!("cargo:warning=lbf-build: resource compilation failed: {e}");
        }
    }
}
