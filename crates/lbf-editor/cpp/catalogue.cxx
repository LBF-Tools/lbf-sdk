// SPDX-License-Identifier: MIT
// LBF Tools: a minimal lexer catalogue so only the lexers we ship are linked
// (instead of Lexilla.cxx, which references all ~125 lexers).
#include <cstring>
#include <string_view>
#include <vector>
#include "ILexer.h"
#include "Scintilla.h"
#include "LexerModule.h"

using namespace Lexilla;

extern const LexerModule lmBash, lmBatch, lmCmake, lmCPP, lmCss, lmDiff, lmHTML, lmJSON, lmLua, lmMake,
    lmMarkdown, lmNull, lmPowerShell, lmProps, lmPython, lmRust, lmSQL, lmTOML, lmXML, lmYAML;

static const LexerModule *const modules[] = {
    &lmBash, &lmBatch, &lmCmake, &lmCPP, &lmCss, &lmDiff, &lmHTML, &lmJSON, &lmLua, &lmMake,
    &lmMarkdown, &lmNull, &lmPowerShell, &lmProps, &lmPython, &lmRust, &lmSQL, &lmTOML, &lmXML, &lmYAML,
};

extern "C" Scintilla::ILexer5 *lbf_create_lexer(const char *name) {
    for (const LexerModule *m : modules) {
        if (m->languageName && std::strcmp(m->languageName, name) == 0) {
            return m->Create();
        }
    }
    return nullptr;
}
