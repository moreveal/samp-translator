// Optional x86 test against a separate texture-managed Dear ImGui checkout.
// The shipping plugin keeps its own pinned UI dependency.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <intrin.h>
#include <cstdio>
#include <cfloat>
#include <atomic>
#include <algorithm>
#include <array>
#include <vector>
#include <string>
#include <functional>
#include <cassert>
#include "imgui.h"
#include "imgui_internal.h"
#include "system_font.h"
#include "atlas.h"
#include "menu/ui.h"
#include "compat.h"

void chat_event(unsigned) {}
extern "C" void room_flow_event(unsigned) {}
extern "C" void room_original(const char *, unsigned, unsigned) {}
extern "C" bool room_find_engine(const unsigned char *, unsigned, void **) { return false; }
namespace room {
bool room_attach(void *, void *, void **) { return false; }
void room_font_event(unsigned) {}
#include "display/room_fallback.inl"
}
#include "display/room_flow.inl"
#include "fixture/imgui_history.inl"
namespace room::atlas {
using system_font::Blob;
std::atomic<unsigned> installed{};
#include "display/room_dynamic.inl"
}
using namespace room::atlas::dynamic;
static_assert(sizeof(ImFontConfig) == sizeof(Config));
static_assert(offsetof(ImFontConfig, DstFont) == offsetof(Config, destination));
static_assert(offsetof(ImFont, Sources) == offsetof(Face, sources));
static_assert(offsetof(ImFontAtlas, Fonts) == offsetof(Atlas, fonts));
static_assert(offsetof(ImFontAtlas, RendererHasTextures) == offsetof(Atlas, textures));
static_assert(offsetof(ImGuiIO, Fonts) == 44);

static Face *__fastcall addSource(Atlas *a, void *, const Config *cfg) {
    return (Face *)((ImFontAtlas *)a)->AddFont((const ImFontConfig *)cfg);
}
static void __fastcall drop(Atlas *a, void *, Face *font) {
    ((ImFontAtlas *)a)->RemoveFont((ImFont *)font);
}
static bool __fastcall containsGlyph(Face *font, void *, unsigned short c) {
    return ((ImFont *)font)->IsGlyphInFont(c);
}
static const unsigned char *getIO() {
    return (const unsigned char *)&ImGui::GetIO();
}
static void __cdecl selectFace(Face *font, float px) {
    ImGui::PushFont((ImFont *)font, px);
}
// Keep the address of the push site stable across font and language changes.
static __declspec(noinline) void beginLine(Face *face, float px) {
    onPush(face, px);
    assert(ImGui::GetFontSize() == px);
}

int main() {
    _set_abort_behavior(0, _WRITE_ABORT_MSG | _CALL_REPORTFAULT);
    int line = room::engine::fixture::room_history_fixture();
    if (line) {
        printf("History fixture failed on line %d\n", line);
        return 1;
    }
    auto ctx = ImGui::CreateContext();
    auto &io = ImGui::GetIO();
    io.DisplaySize = {1280,720};
    io.IniFilename = io.LogFilename = nullptr;
    io.BackendFlags |= ImGuiBackendFlags_RendererHasTextures;
    auto atlas = io.Fonts;
    auto def = atlas->AddFontDefault();
    system_font::File base, icons, korean, chinese;
    auto load = [&](system_font::File &file, const wchar_t *name, bool merge) {
        auto blob = file.open(name);
        assert(blob);
        ImFontConfig cfg;
        cfg.MergeMode = merge;
        cfg.FontDataOwnedByAtlas = false;
        return atlas->AddFontFromMemoryTTF(const_cast<void *>(blob->data), blob->size, 20.f, &cfg);
    };
    auto latin = load(base, L"arialbd.ttf", false);
    auto symbol = load(icons, L"seguisym.ttf", true);
    auto ko = korean.open(L"malgunbd.ttf");
    auto zh = chinese.open(L"msyhbd.ttc");
    assert(def && latin && symbol == latin && ko && zh);
    api = {getIO, (Add)addSource, (Remove)drop, (Contains)containsGlyph, nullptr,
           unsigned(uintptr_t(&ctx->Font) - uintptr_t(&io))};
    push = selectFace;
    auto before = atlas->Sources.Size;
    for (int i = 0; i < 11; ++i) {
        ImGui::NewFrame();
        ImGui::Begin("Settings");
        auto face = i < 3 ? def : latin;
        supplement.store(i < 6 ? ko : (i < 9 ? zh : nullptr));
        beginLine((Face *)face, 18.f + i);
        auto selected = ImGui::GetFont();
        assert(valid((Atlas *)atlas, (Face *)face));
        bool extra = i == 2 || i == 4 || i == 5 || i == 7 || i == 8;
        assert((selected != face) == extra);
        assert(atlas->Fonts.Size == 2 + extra);
        char text[1024] = "English";
        if (i > 0 && i < 6) strcpy_s(text, "한국어");
        if (i >= 6 && i < 9) strcpy_s(text, "翻译");
        auto ready = apply(text, sizeof(text));
        assert(ready == (i != 1 && i != 3 && i != 6));
        if (ready) {
            assert(ImGui::CalcTextSize(text).x > 0);
            ImGui::TextUnformatted(text);
            if (extra) {
                auto c = ImWchar(i < 6 ? 0xd55c : 0x7ffb);
                auto baked = selected->GetFontBaked(ImGui::GetFontSize());
                assert(baked->FindGlyphNoFallback(c));
                assert(baked->FindGlyphNoFallback('Q')->SourceIdx == 0);
                assert(!face->IsGlyphInFont(c));
                assert(selected->Sources.Size == face->Sources.Size + 1);
            }
        }
        ImGui::PopFont();
        onPush((Face *)face, 22.f);
        assert(ImGui::GetFont() == face);
        ImGui::TextUnformatted("Unrelated window");
        ImGui::PopFont();
        ImGui::End();
        ImGui::Render();
    }
    assert(atlas->Sources.Size == before && atlas->Fonts.Size == 2);
    ImGui::DestroyContext(ctx);
    puts("History, selected face, icon source, language changes and restoration passed");
    return 0;
}
