#include "../editor/input.h"
#include "../system_font.h"
#include <cmath>
#include <chrono>
#include <set>
#include "imgui.h"
#include "imgui_internal.h"
#include "imgui_impl_dx9.h"

extern "C" bool st_end_scene(void *,void *,void **);
extern "C" void chat_event(unsigned);
extern "C" void ui_font_upload_failed();
extern "C" void ui_overlay_event(unsigned);
namespace {

Snapshot latest;
int scrollTest = -1;
int autoStep = -1;
ImVec2 sourcePoint{}, autoPoint{}, manualPoint{};
int localeTest = -1;
ImVec2 localePoint{};
bool localeOpened = false;
int chineseMenuTest = -1;
ImVec2 chineseMenuPoint{};
// Preview frames use the real item rectangles and ImGui hover state.
struct TipProbe {
    int item = -1;
    int step = 0;
    ImVec2 point{};
    const char *shown = nullptr;
} tipProbe;
struct ResumeProbe {
    int check = 0, pass = 0;
    ImVec2 power{}, bubble{}, label{};
    void remember(ImVec2 &target) const {
        const auto a = ImGui::GetItemRectMin(), b = ImGui::GetItemRectMax();
        target = {(a.x+b.x)*.5f, (a.y+b.y)*.5f};
    }
} resumeProbe;
bool previewAnimation = false;
bool hoverTip(int item) {
    if (tipProbe.item == item) {
        const auto a = ImGui::GetItemRectMin(), b = ImGui::GetItemRectMax();
        tipProbe.point = {(a.x+b.x)*.5f, (a.y+b.y)*.5f};
    }
    return ImGui::IsItemHovered();
}
void showTip(int item, const char *text) {
    if (tipProbe.item == item)
        tipProbe.shown = text;
    ImGui::SetTooltip("%s", text);
}
int listWheel = 0;
ImVec2 scrollPoint{};
bool scrolled = false;
bool testDestination = false;
int testSelected = -1;
ImGuiContext *ctx = nullptr;
IDirect3DDevice9 *device = nullptr;
bool menu = false, enabled = false;
ImVec2 menuOffset{}, menuMeasured{448, 400};
bool menuDragging = false;
int moveTest = -1;
ImVec2 movePoint{}, moveStart{};
int choice = 0, src = 0, dst = 1, locale = 0;
constexpr int englishLocale = 1, chineseLocale = 3;
int textLocale = 0;
bool menuHanAvailable = false;
unsigned options = 47;
constexpr unsigned screenTextOff = 1024;
constexpr unsigned cefTextOff = 2048;
constexpr unsigned objectText = 4096;
constexpr unsigned learning = 8192, automatic = 16384, sameLanguage = 32768;
constexpr unsigned sourceMask = learning | automatic | sameLanguage;
constexpr unsigned optionMask = sourceMask | 815 | screenTextOff | cefTextOff | objectText;

auto accent = ImVec4(.80f, .70f, 1.f, 1);
auto muted = ImVec4(.76f, .72f, .83f, 1);
const char *tr(const char *ru, const char *en, const char *uk, const char *zh) {
    return textLocale == englishLocale ? en : textLocale == 2 ? uk : textLocale == chineseLocale ? zh : ru;
}
#include "routes.h"
const char *bookTitles[][4] = {
    {"Словарь команд","Command dictionary","Словник команд","命令词典"},
    {"Изменить команду","Edit command","Змінити команду","编辑命令"},
    {"Новая команда","New command","Нова команда","新命令"},
    {"Перевод словаря","Translate dictionary","Переклад словника","翻译词典"},
    {"Переименовать категорию","Rename category","Перейменувати категорію","重命名分类"}
};
const char *languages[][languageCount] = {
    {"Английский", "Русский", "Украинский", "Белорусский", "Итальянский", "Болгарский", "Испанский",
     "Немецкий", "Польский", "Сербский", "Французский", "Румынский", "Португальский", "Корейский",
     "Китайский", "Арабский", "Иврит"},
    {
#include "english_languages.inc"
    },
    {"Англійська", "Російська", "Українська", "Білоруська", "Італійська", "Болгарська", "Іспанська",
     "Німецька", "Польська", "Сербська", "Французька", "Румунська", "Португальська", "Корейська",
     "Китайська", "Арабська", "Іврит"},
    {"英语", "俄语", "乌克兰语", "白俄罗斯语", "意大利语", "保加利亚语", "西班牙语", "德语", "波兰语",
     "塞尔维亚语", "法语", "罗马尼亚语", "葡萄牙语", "韩语", "中文", "阿拉伯语", "希伯来语"}};
const char *locales[] = {"RU", "EN", "UA", "ZH"};
const char *localeHelp() {
    if (locale == chineseLocale && !menuHanAvailable)
        return "Install Simplified Chinese fonts in Windows, then restart SAMP Translator.";
    return tr("Язык меню", "Menu language", "Мова меню", "菜单语言");
}
void selectLanguage(int &selected, int &other, int next) {
    if (next == other)
        other = selected;
    selected = next;
}
bool testLanguageSelection(bool destination) {
    if (IM_ARRAYSIZE(routes) != 1 + languageCount * (languageCount - 1))
        return false;
    for (int from = 0; from < IM_ARRAYSIZE(languages[0]); ++from) {
        for (int to = 0; to < IM_ARRAYSIZE(languages[0]); ++to) {
            if (from == to)
                continue;
            int left = from, right = to;
            if (destination)
                selectLanguage(right, left, from);
            else
                selectLanguage(left, right, to);
            if (left != to || right != from)
                return false;
            int third = (from + 1) % IM_ARRAYSIZE(languages[0]);
            if (third != to) {
                selectLanguage(right, left, third);
                if (left != to || right != third)
                    return false;
            }
        }
    }
    return true;
}
int route() {
    for (int i = 1; i < IM_ARRAYSIZE(routes); ++i)
        if (routes[i].src == src && routes[i].dst == dst)
            return i;
    return 0;
}
#include "fonts.inl"
void style() {
    using namespace ImGui;
    auto &s = GetStyle();
    s.WindowRounding = 13;
    s.FrameRounding = 7;
    s.PopupRounding = 8;
    s.WindowPadding = {14, 11};
    s.FramePadding = {9, 5};
    s.ItemSpacing = {8, 6};
    s.ItemInnerSpacing = {7, 2};
    s.WindowBorderSize = 1;
    s.PopupBorderSize = 1;
    s.Colors[ImGuiCol_WindowBg] = {.077f, .065f, .112f, 1.f};
    s.Colors[ImGuiCol_PopupBg] = {.105f, .084f, .15f, 1};
    s.Colors[ImGuiCol_Border] = {.31f, .255f, .415f, .93f};
    s.Colors[ImGuiCol_Separator] = {.27f, .225f, .355f, .92f};
    s.Colors[ImGuiCol_FrameBg] = {.153f, .123f, .217f, 1};
    s.Colors[ImGuiCol_Button] = {.236f, .184f, .327f, 1};
    s.Colors[ImGuiCol_Text] = {.962f, .948f, 1, 1};
    s.Colors[ImGuiCol_TitleBg] = s.Colors[ImGuiCol_TitleBgActive] = {.234f, .152f, .356f, 1};
    for (auto k : {ImGuiCol_FrameBgHovered, ImGuiCol_ButtonHovered, ImGuiCol_HeaderHovered, ImGuiCol_Header})
        s.Colors[k] = {.322f, .231f, .476f, 1};
    for (auto k : {ImGuiCol_FrameBgActive, ImGuiCol_ButtonActive, ImGuiCol_HeaderActive})
        s.Colors[k] = {.417f, .288f, .616f, 1};
    s.ScrollbarSize = 9;
    s.ScrollbarRounding = 6;
    s.Colors[ImGuiCol_ScrollbarGrab] = {.51f, .35f, .78f, 1};
    s.Colors[ImGuiCol_ScrollbarGrabHovered] = accent;
    s.Colors[ImGuiCol_PlotHistogram] = {.63f, .44f, .98f, 1};
    s.Colors[ImGuiCol_TextDisabled] = {.78f, .75f, .86f, 1};
    s.Colors[ImGuiCol_CheckMark] = accent;
}
float ease(ImGuiID id, bool active) {
    using namespace ImGui;
    auto now = GetTickCount64();
    auto store = GetStateStorage();
    float v = store->GetFloat(id, active ? 1.f : 0.f);
    auto last = unsigned(store->GetInt(id ^ 0xd68c15df, unsigned(now)));
    // Hidden test frames can share one clock tick. Advance switches using the fixture clock.
    float dt = previewAnimation ? .1f : std::min(250u, unsigned(now) - last) * .001f;
    v += ((active ? 1.f : 0.f) - v) * (1 - std::exp(-dt * 21));
    store->SetInt(id ^ 0xd68c15df, int(now));
    store->SetFloat(id, v);
    return v;
}
void toggleRow(const char *label, unsigned mask, float width, unsigned *setting = nullptr,
               bool available = true) {
    using namespace ImGui;
    bool power = !label || mask == 16;
    PushID(int(mask));
    auto pos = GetCursorScreenPos();
    if (InvisibleButton("switch", {width, 24})) {
        if (setting) *setting ^= 1;
        else options ^= mask;
    }
    bool on = setting ? *setting != 0 : ((options ^ (screenTextOff | cefTextOff)) & mask) != 0;
    float t = available ? ease(GetID("on"), on) : 0.f;
    float hover = ease(GetID("hover"), IsItemHovered());
    auto d = GetWindowDrawList();
    float x = pos.x + width - 32, y = pos.y + 3;
    if (!power) {
        d->AddRectFilled({pos.x - 5, pos.y - 2}, {pos.x + width + 5, pos.y + 26},
                         IM_COL32(173, 125, 255, int(22 * hover)), 6);
        d->AddText({pos.x, pos.y + 3},
                   GetColorU32(on || IsItemHovered() ? ImGuiCol_Text : ImGuiCol_TextDisabled), label);
    }
    d->AddRectFilled({x - 2, y - 2}, {x + 34, y + 20}, IM_COL32(154, 99, 255, int(t * (18 + 22 * hover))),
                     11);
    d->AddRectFilled({x, y}, {x + 32, y + 18},
                     GetColorU32(ImVec4(.25f + .32f * t, .22f + .16f * t, .34f + .62f * t, 1)), 10);
    auto cx = x + 9 + 14 * t;
    d->AddCircleFilled({cx, y + 10}, 6.6f, IM_COL32(13, 7, 28, 58));
    d->AddCircleFilled({cx, y + 9}, 6.f + .6f * hover,
                       GetColorU32(ImVec4(.77f + .23f * t, .73f + .27f * t, .86f + .14f * t, 1)));
    PopID();
}
// Keep the flags independent of the installed font and its emoji coverage.
void localeFlag(ImDrawList *draw, float left, float center, int language) {
    const float x = std::round(left), y = std::round(center) - 6;
    auto band = [&](float top, float bottom, ImU32 color) {
        draw->AddRectFilled({x, y + top}, {x + 18, y + bottom}, color);
    };
    if (language == 0) {
        band(0, 4, IM_COL32_WHITE);
        band(4, 8, IM_COL32(0, 57, 166, 255));
        band(8, 12, IM_COL32(213, 43, 30, 255));
    } else if (language == 1) {
        const auto red = IM_COL32(200, 16, 46, 255);
        band(0, 12, IM_COL32(1, 33, 105, 255));
        draw->PushClipRect({x, y}, {x + 18, y + 12}, true);
        for (float dy : {-6.f, 6.f}) {
            ImVec2 a{x, y + 6 - dy}, b{x + 18, y + 6 + dy};
            draw->AddLine(a, b, IM_COL32_WHITE, 2.8f);
            draw->AddLine(a, b, red, 1.f);
        }
        band(4, 8, IM_COL32_WHITE);
        draw->AddRectFilled({x + 7, y}, {x + 11, y + 12}, IM_COL32_WHITE);
        band(5, 7, red);
        draw->AddRectFilled({x + 8, y}, {x + 10, y + 12}, red);
        draw->PopClipRect();
    } else if (language == 2) {
        band(0, 6, IM_COL32(0, 87, 183, 255));
        band(6, 12, IM_COL32(255, 215, 0, 255));
    } else {
        band(0, 12, IM_COL32(222, 41, 28, 255));
        auto star = [&](float cx, float cy, float r, ImU32 col) {
            ImVec2 pts[10];
            for (int i = 0; i < 10; i++) {
                float a = -1.5708f + i * 0.6283f, rr = i % 2 ? r * .42f : r;
                pts[i] = {cx + cosf(a) * rr, cy + sinf(a) * rr};
            }
            draw->AddConcavePolyFilled(pts, 10, col);
        };
        star(x + 5, y + 4, 3.4f, IM_COL32(255, 222, 0, 255));
        for (float sx : {9.5f, 12.5f})
            for (float sy : {2.5f, 5.5f})
                star(x + sx, y + sy, 1.1f, IM_COL32(255, 222, 0, 255));
    }
}
// ImGui draws glyphs in buffer order. Only reorder the visible line, never
// the draft used for editing, alignment, encoding or sending.
std::string visualLine(const char *text, int len) {
    if (!std::any_of(text, text + len, [](unsigned char c) { return c >= 0xd6 && c <= 0xdb; }))
        return {};
    using Transform = unsigned(__cdecl *)(void *, const wchar_t *, int, wchar_t *, int,
                                         unsigned char, int, unsigned char, int, int, unsigned, int *);
    static auto transform = []() -> Transform {
        auto icu = LoadLibraryExW(L"icu.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        return icu ? reinterpret_cast<Transform>(GetProcAddress(icu, "ubiditransform_transform")) : nullptr;
    }();
    if (!transform)
        return {};
    std::wstring logical(len, 0), visual(len * 2 + 1, 0);
    int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, len, logical.data(), len);
    if (!n)
        return {};
    // ICU default paragraph direction, logical to visual LTR, mirror punctuation
    // and shape Arabic letters. Windows versions without ICU keep the input.
    int error = 0;
    int count = transform(nullptr, logical.data(), n, visual.data(), int(visual.size()),
                          0xfe, 0, 0, 1, 1, 8, &error);
    if (error > 0 || count <= 0 || count > int(visual.size()))
        return {};
    std::string result(count * 4, 0);
    result.resize(WideCharToMultiByte(CP_UTF8, 0, visual.data(), count, result.data(),
                                      int(result.size()), nullptr, nullptr));
    return result;
}

bool pick(const char *id, int &index, const char **items, int count, float width,
          const char *autoLabel = nullptr, const char *preview = nullptr) {
    using namespace ImGui;
    auto p = GetCursorScreenPos();
    SetNextItemWidth(width);
    if (count > 7) {
        // With half a gap at either edge, one notch leaves seven complete rows.
        PushStyleVar(ImGuiStyleVar_WindowPadding,
                     {GetStyle().WindowPadding.x, GetStyle().ItemSpacing.y * .5f});
        SetNextWindowSizeConstraints({width + 30, 0}, {width + 30, 7 * GetTextLineHeightWithSpacing()});
    }
    const bool flags = items == locales;
    if (flags && (localeTest >= 0 || chineseMenuTest >= 0))
        localePoint = {p.x + 14, p.y + GetFrameHeight() * .5f};
    bool open = BeginCombo(id, flags || preview ? "" : items[index], ImGuiComboFlags_NoArrowButton);
    if (flags) {
        localeOpened = open;
        if (open)
            PushStyleVar(ImGuiStyleVar_SelectableTextAlign, {1, 0});
    }
    if (count > 7)
        PopStyleVar();
    bool changed = false;
    if (open) {
        if (count > 7 && !IsWindowAppearing() && GetScrollY() > 0)
            chat_event(8192);
        if (count > 7 && listWheel && !IsWindowAppearing()) {
            chat_event(4096);
            float step = GetTextLineHeightWithSpacing() * 3.f;
            SetScrollY(
                std::clamp(GetScrollY() - step * float(listWheel) / WHEEL_DELTA, 0.f, GetScrollMaxY()));
        }
        if (scrollTest >= 0 && count > 7) {
            scrollPoint = {GetWindowPos().x + 28, GetWindowPos().y + 38};
            scrolled = false;
        }
        int fullRows = 0;
        for (int i = autoLabel ? -1 : 0; i < count; ++i) {
            auto pos = GetCursorScreenPos();
            if (scrollTest >= 0 && count > 7 && pos.y >= GetWindowPos().y &&
                pos.y + GetTextLineHeight() <= GetWindowPos().y + GetWindowHeight())
                ++fullRows;
            if (autoLabel && autoStep >= 0 && (i == -1 || i == 0))
                (i < 0 ? autoPoint : manualPoint) = {pos.x + 30, pos.y + 7};
            bool selected = i == index;
            if (selected)
                PushStyleColor(ImGuiCol_Text, accent);
            if (Selectable(i < 0 ? autoLabel : items[i], selected)) {
                index = i;
                changed = true;
            }
            if (flags && i == chineseLocale && chineseMenuTest >= 0) {
                const auto a = GetItemRectMin(), b = GetItemRectMax();
                chineseMenuPoint = {(a.x + b.x) * .5f, (a.y + b.y) * .5f};
            }
            if (flags)
                localeFlag(GetWindowDrawList(), pos.x, pos.y + GetTextLineHeight() * .5f, i);
            if (selected) {
                if (count > 7) {
                    const float x = pos.x + width - 9, y = pos.y + 8;
                    auto mark = GetWindowDrawList();
                    mark->AddLine({x - 4, y}, {x - 1, y + 3}, GetColorU32(accent), 1.7f);
                    mark->AddLine({x - 1, y + 3}, {x + 5, y - 4}, GetColorU32(accent), 1.7f);
                }
                SetItemDefaultFocus();
                PopStyleColor();
            }
        }
        if (scrollTest >= 0 && count > 7)
            scrolled = std::abs(GetScrollY() - 3.f * GetTextLineHeightWithSpacing()) < 1.f &&
                       fullRows == 7 && index == testSelected;
        if (flags)
            PopStyleVar();
        EndCombo();
    }
    float x = p.x + width - 15, y = p.y + GetFrameHeight() * .5f;
    auto d = GetWindowDrawList();
    if (preview) {
        const float left = p.x + GetStyle().FramePadding.x;
        const float textY = p.y + GetStyle().FramePadding.y;
        if (preview == autoLabel) {
            d->AddText({left, textY}, GetColorU32(accent), preview);
        } else {
            d->AddText({left, textY}, GetColorU32(ImGuiCol_Text), preview);
            const char *tag = tr("(авто)", "(auto)", "(авто)", "（自动）");
            d->AddText({left + CalcTextSize(preview).x + 5, textY}, GetColorU32(accent), tag);
        }
    }
    if (flags) {
        localeFlag(d, p.x + 9, y, index);
        d->AddText({p.x + 33, y - GetTextLineHeight() * .5f}, GetColorU32(ImGuiCol_Text), items[index]);
    }
    d->AddLine({x - 4, y - 2}, {x, y + 2}, GetColorU32(accent), 1.6f);
    d->AddLine({x, y + 2}, {x + 4, y - 2}, GetColorU32(accent), 1.6f);
    return changed;
}
#include "models.inl"
#include "dictionary.inl"
bool navigationButton(const char *id, const char *title, book::Icon icon,
                      float width, float height, bool selected = false) {
    using namespace ImGui;
    const auto at = GetCursorScreenPos();
    const bool clicked = InvisibleButton(id,{width,height});
    const bool lit = selected || IsItemHovered();
    const auto end = GetItemRectMax();
    const float mid = at.y + height * .5f;
    auto draw = GetWindowDrawList();
    draw->AddRectFilled(at,end,lit ? IM_COL32(58,42,85,255) : IM_COL32(37,29,54,255),7);
    draw->AddRect(at,end,book::tint(book::lilac,lit ? 136 : 48),7);
    book::symbol(icon,at.x+19,mid,book::lilac);
    book::label(at.x+36,mid,book::white,title);
    book::symbol(book::Icon::Right,end.x-16,mid,lit ? book::lilac : book::quiet);
    return clicked;
}
namespace diskCache { bool browsing(); }
extern "C" bool onlineKeyboard(UINT msg, WPARAM key) {
    if (!ctx || !menu || (!panel && !book::state.open && !diskCache::browsing()) || ImGui::GetCurrentContext() != ctx)
        return false;
    auto &io = ImGui::GetIO();
    if (msg == WM_KILLFOCUS) {
        io.ClearInputKeys();
        io.ClearEventsQueue();
        return false;
    }
    const bool typing=io.WantTextInput;
    if(!typing && msg!=WM_KEYUP)return false;
    if (msg == WM_CHAR) {
        if ((book::state.open || diskCache::browsing()) && key >= 32 && key <= 65535)
            io.AddInputCharacterUTF16(ImWchar16(key));
        else if (key >= 32 && key < 127)
            io.AddInputCharacter(unsigned(key));
        return true;
    }
    if (msg != WM_KEYDOWN && msg != WM_KEYUP)
        return false;
    ImGuiKey k = ImGuiKey_None;
    switch (key) {
    case VK_BACK:
        k = ImGuiKey_Backspace;
        break;
    case VK_RETURN:
        k = ImGuiKey_Enter;
        break;
    case VK_DELETE:
        k = ImGuiKey_Delete;
        break;
    case VK_LEFT:
        k = ImGuiKey_LeftArrow;
        break;
    case VK_RIGHT:
        k = ImGuiKey_RightArrow;
        break;
    case VK_HOME:
        k = ImGuiKey_Home;
        break;
    case VK_END:
        k = ImGuiKey_End;
        break;
    case VK_ESCAPE:
        k = ImGuiKey_Escape;
        break;
    case VK_LCONTROL:
    case VK_RCONTROL:
    case VK_CONTROL:
        k = ImGuiMod_Ctrl;
        break;
    case 'A':
        k = ImGuiKey_A;
        break;
    case 'C': k=ImGuiKey_C; break;
    case 'V': k=ImGuiKey_V; break;
    case 'X': k=ImGuiKey_X; break;
    case 'Z': k=ImGuiKey_Z; break;
    case 'Y': k=ImGuiKey_Y; break;
    case VK_LSHIFT:
    case VK_RSHIFT:
    case VK_SHIFT: k=ImGuiMod_Shift; break;
    case VK_MENU: k=ImGuiMod_Alt; break;
    case VK_TAB: k=ImGuiKey_Tab; break;
    case VK_INSERT: k=ImGuiKey_Insert; break;

    default:
        break;
    }
    if (k != ImGuiKey_None)
        io.AddKeyEvent(k, msg == WM_KEYDOWN);
    return typing;
}
const char *unavailableReason(unsigned bit) {
    if (bit == 4)
        return tr("Переводчик не смог подключиться к отрисовке реплик над игроками.",
                  "The translator could not access the way this client draws chat bubbles.",
                  "Перекладач не зміг підключитися до відображення реплік над гравцями.",
                  "翻译器无法访问此客户端的聊天气泡绘制功能。");
    if (bit == 8)
        return tr("Переводчик не смог подключиться к отрисовке 3D-надписей.",
                  "The translator could not access the way this client draws 3D labels.",
                  "Перекладач не зміг підключитися до відображення 3D-написів.",
                  "翻译器无法访问此客户端的 3D 标识绘制功能。");
    if (bit == 256 || bit == 512)
        return tr("В этой сборке не удалось подключиться к полю ввода. Отправка работает как обычно.",
                  "The translator could not access this client's input field. You can still send the original text.",
                  "У цій збірці не вдалося підключитися до поля введення. Надсилання працює як завжди.",
                  "翻译器无法访问此客户端的输入框。你仍然可以发送原文。");
    return tr("Переводчик не смог подключиться к отрисовке этого текста в вашей сборке.",
              "The translator could not access this client's text renderer for this feature.",
              "Перекладач не зміг підключитися до відображення цього тексту у вашій збірці.",
              "翻译器无法访问此客户端中绘制这类文字的功能。");
}

void featureTip(unsigned bit, bool available, bool toggle, const char *help) {
    using namespace ImGui;
    if (toggle && available && enabled)
        return;
    const int probe = !toggle && bit == screenTextOff ? 3 :
                      !available && !toggle && bit == 8 ? 4 :
                      !available && toggle && bit == 4 ? 5 : -1;
    if (probe >= 0 && tipProbe.item == probe)
        hoverTip(probe);
    if (!IsItemHovered(ImGuiHoveredFlags_AllowWhenDisabled | ImGuiHoveredFlags_DelayNormal))
        return;
    const char *text = available ? help : unavailableReason(bit);
    if (probe >= 0 && tipProbe.item == probe)
        tipProbe.shown = text;
    BeginTooltip();
    PushTextWrapPos(300);
    if (!available)
        TextColored(accent, "%s", tr("Недоступно в этой сборке", "Unavailable in this client",
                                     "Недоступно в цій збірці", "此客户端无法使用"));
    TextUnformatted(text);
    if (!available)
        TextUnformatted(tr("Проверьте SAMPTranslator/startup.log или попробуйте другую сборку клиента.",
                           "Check SAMPTranslator/startup.log or try another client build.",
                           "Перевірте SAMPTranslator/startup.log або спробуйте іншу збірку клієнта.",
                           "请查看 SAMPTranslator/startup.log 或尝试其他客户端版本。"));
    else if (!enabled)
        TextUnformatted(tr("Перевод на паузе. Включите перевод переключателем вверху.",
                           "Translation is paused. Use the switch at the top to resume.",
                           "Переклад призупинено. Увімкніть переклад перемикачем угорі.",
                           "翻译已暂停。请打开顶部的总开关。"));
    PopTextWrapPos();
    EndTooltip();
}

extern "C" unsigned translation_cache(unsigned action, unsigned *out);
struct CacheItem { unsigned long long id; unsigned flags; char source[2048], text[2048]; };
extern "C" unsigned cache_view(unsigned,unsigned,const char*,CacheItem*,unsigned long long);
namespace diskCache {
enum Action : unsigned { Query, Enable, Disable, ClearServer, ClearAll, Assist, Unassist };
enum Status : unsigned { Unavailable, Loading, Ready, Error };
struct Page {
    bool open = false;
    Action pending = Query;
    bool assisted=false, browse=false, saved=false, refresh=true, reset=true;
    unsigned number=0, count=0;
    unsigned long long confirm=0;
    char search[128]{};
    double after=0, notice=0;
    unsigned sample[6] = {1, 847120, 3870208, 126, 918, Ready};
};
Page page;
bool browsing(){ return page.open && page.browse; }
#include "cache.inl"
const char *title() {
    return tr("Кэш переводов","Translation cache","Кеш перекладів","翻译缓存");
}
ImVec2 linkCenter;
void link(float width) {
    using namespace ImGui;
    const auto at = GetCursorScreenPos();
    if (InvisibleButton("##cache",{width,24})) {
        panel = false;
        page.open = true;
    }
    const auto end = GetItemRectMax();
    linkCenter = {at.x+width*.5f,at.y+12};
    const bool hot = IsItemHovered() || IsItemActive();
    auto draw = GetWindowDrawList();
    if (hot)
        draw->AddRectFilled({at.x-6,at.y},end,book::tint(book::lilac,30),6);
    const auto color = hot ? book::white : book::lilac;
    draw->AddText({at.x,at.y+3},color,title());
    book::symbol(book::Icon::Right,end.x-16,at.y+12,color);
    book::tip(tr("Сохранённые переводы и место на диске","Saved translations and disk usage",
                 "Збережені переклади та місце на диску","已保存的翻译和磁盘用量"));
}
void back() {
    if(page.confirm) page.confirm=0;
    else if(page.browse) page.browse=false;
    else if (page.pending != Query) page.pending = Query;
    else page = {};
}
void sizeLabel(char (&out)[32], unsigned bytes) {
    constexpr const char *units[] = {"B","KiB","MiB","GiB"};
    double value = bytes;
    int unit = 0;
    while (value >= 1024 && unit < 3) { value /= 1024; ++unit; }
    snprintf(out,sizeof out,"%.*f %s",unit && value < 100 ? 1 : 0,value,units[unit]);
}
void draw(bool demo) {
    using namespace ImGui;
    using book::Icon;
    using book::Tone;
    unsigned stats[6]{};
    auto apply = [&](Action action) {
        if (!demo) return translation_cache(action,stats) != 0;
        auto &data = page.sample;
        if(action==Assist || action==Unassist) page.assisted=action==Assist;
        if (action == Enable || action == Disable) data[0] = action == Enable;
        if (action == ClearServer || action == ClearAll) {
            data[2] = action == ClearAll ? 0 : data[2] - data[1];
            data[1] = data[4] = 0;
        }
        std::copy_n(data,6,stats);
        return true;
    };
    const bool attached = apply(Query);
    const bool error = attached && stats[5] == Error;
    const bool ready = error || (attached && stats[5] == Ready);
    if (!ready) page.pending = Query;
    const auto size = GetIO().DisplaySize;
    const float width=std::min(page.browse?528.f:448.f,size.x-10);
    const float height=page.browse ? std::min(486.f,size.y-12) : error ? 372.f : 344.f;
    SetNextWindowPos({size.x*.5f,size.y*.5f},ImGuiCond_Always,{.5f,.5f});
    SetNextWindowSize({width,height});
    PushStyleVar(ImGuiStyleVar_WindowRounding,16);
    PushStyleVar(ImGuiStyleVar_WindowPadding,{18,14});
    PushStyleColor(ImGuiCol_WindowBg,IM_COL32(22,18,33,255));
    PushStyleColor(ImGuiCol_Border,IM_COL32(79,65,112,255));
    Begin("###translation-cache",nullptr,ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoSavedSettings |
          ImGuiWindowFlags_NoMove | ImGuiWindowFlags_NoScrollWithMouse);
    const auto top = GetWindowPos();
    const float x = top.x+18, w = width-36;
    float y = top.y;
    auto d = GetWindowDrawList();
    book::gradient({top.x+1,y+1},{top.x+width-1,y+56},IM_COL32(52,36,82,255),IM_COL32(32,26,49,255),
                   15,ImDrawFlags_RoundCornersTop);
    d->AddLine({top.x+1,y+56},{top.x+width-1,y+56},book::line);
    const bool leave = book::action("##back",{x-5,y+13},30,30,Icon::Back,nullptr,Tone::Plain,book::backLabel());
    book::label(x+34,y+28,book::white,page.browse ? entriesTitle() : title());
    if (!ready) {
        const bool loading = attached && stats[5] == Loading;
        book::emptyState(x,y+56,w,height-56,
            loading ? tr("Загрузка кэша…","Loading cache…","Завантаження кешу…","正在加载缓存…") :
                      tr("Кэш недоступен","Cache unavailable","Кеш недоступний","缓存不可用"),
            loading ? "" : tr("Подключитесь к серверу.","Connect to a server.","Підключіться до сервера.","请连接服务器。"),
            Icon::Folder);
    } else if(page.browse){
        entries(x,y,w,height,demo,stats[0]!=0,error);
    } else {
        if (error) {
            book::label(x,y+79,book::red,tr("Ошибка диска. Проверьте доступ или очистите кэш.",
                "Disk error. Check access or clear the cache.",
                "Помилка диска. Перевірте доступ або очистіть кеш.","磁盘错误。请检查访问权限或清除缓存。"));
            y += 28;
        }
        unsigned on = stats[0];
        SetCursorScreenPos({x,y+68});
        BeginDisabled(page.pending != Query);
        if(navigationButton("##browse",entriesTitle(),Icon::Book,w,35)){
            page.browse=true;
            page.refresh=page.reset=true;
            page.after=0;
        }
        EndDisabled();
        SetCursorScreenPos({x,y+112});
        BeginDisabled(page.pending != Query);
        toggleRow(tr("Сохранять переводы этого сервера","Save translations for this server",
                     "Зберігати переклади цього сервера","保存此服务器的翻译"),256,w,&on);
        EndDisabled();
        if (on != stats[0]) apply(on ? Enable : Disable);
        const unsigned flags=demo ? unsigned(page.assisted)*2 : cache_view(0,0,nullptr,nullptr,0);
        unsigned assist=(flags>>1)&1;
        SetCursorScreenPos({x,y+147});
        BeginDisabled(page.pending != Query);
        toggleRow(tr("Помощь модели (+токены)","Model assistance (extra tokens)",
                     "Допомога моделі (+токени)","模型辅助（额外令牌）"),512,w,&assist);
        book::tip(tr("До 40% сверху. Примеры могут включать чат.","Up to 40% extra. Examples may include chat.",
                     "До 40% додатково. Приклади можуть містити чат.","最多额外 40%。示例可能包含聊天。"));
        if (assist!=((flags>>1)&1)) apply(assist ? Assist : Unassist);
        EndDisabled();
        y+=16;
        char local[32],total[32],hits[32],stored[32];
        sizeLabel(local,stats[1]);
        sizeLabel(total,stats[2]);
        snprintf(hits,sizeof hits,"%u",stats[3]);
        snprintf(stored,sizeof stored,"%u",stats[4]);
        d->AddRectFilled({x,y+168},{x+w,y+228},book::paper,9);
        d->AddLine({x+w*.5f,y+178},{x+w*.5f,y+218},book::line);
        book::label(x+13,y+186,book::soft,tr("Сохранено","Saved entries","Збережено","已保存"));
        book::label(x+13,y+209,book::white,stats[0]?stored:"—");
        book::label(x+w*.5f+13,y+186,book::soft,tr("Из кэша за сеанс","Hits this session","З кешу за сеанс","本次连接命中次数"));
        book::label(x+w*.5f+13,y+209,book::palette[1],hits);
        char hereLabel[128], allLabel[128];
        snprintf(hereLabel,sizeof hereLabel,"%s · %s",tr("Этот сервер","This server","Цей сервер","此服务器"),local);
        snprintf(allLabel,sizeof allLabel,"%s · %s",tr("Все серверы","All servers","Усі сервери","所有服务器"),total);
        const float half = (w-10)*.5f;
        if (page.pending == Query) {
            book::label(x,y+257,book::soft,tr("Очистить кэш","Clear cache","Очистити кеш","清除缓存"));
            BeginDisabled(!error && !stats[1] && !stats[4]);
            if (book::action("##clear-server",{x,y+275},half,36,Icon::Trash,
                hereLabel,Tone::Soft))
                page.pending = ClearServer;
            EndDisabled();
            BeginDisabled(!error && !stats[2] && !stats[4]);
            if (book::action("##clear-all",{x+half+10,y+275},half,36,Icon::Trash,
                allLabel,Tone::Soft))
                page.pending = ClearAll;
            EndDisabled();
        } else {
            book::label(x,y+257,book::red,page.pending == ClearAll ?
                tr("Очистить кэш всех серверов?","Clear the cache for all servers?",
                   "Очистити кеш усіх серверів?","清除所有服务器的缓存？") :
                tr("Очистить кэш этого сервера?","Clear the cache for this server?",
                   "Очистити кеш цього сервера?","清除此服务器的缓存？"));
            // A second click at the original position always cancels.
            const float cancelX = page.pending == ClearAll ? x+half+10 : x;
            const float confirmX = page.pending == ClearAll ? x : x+half+10;
            if (book::action("##confirm",{confirmX,y+275},half,36,Icon::Trash,
                tr("Очистить","Clear","Очистити","清除"),Tone::Danger)) {
                apply(page.pending);
                page.pending = Query;
            }
            if (book::action("##cancel",{cancelX,y+275},half,36,Icon::None,
                tr("Отмена","Cancel","Скасувати","取消"),Tone::Soft))
                page.pending = Query;
        }
    }
    End();
    PopStyleColor(2);
    PopStyleVar(2);
    if (leave) back();
}
} // namespace diskCache

void settings(const Frame &f) {
    using namespace ImGui;
    const int oldSrc = src, oldDst = dst, oldLocale = locale;
    const unsigned oldOptions = options;
    const bool oldEnabled = enabled;
    auto size = GetIO().DisplaySize;
    if (panel && compactPanel()) {
        modelPanel();
        return;
    }
    if (menuDragging && GetIO().MouseDown[0]) {
        menuOffset.x += GetIO().MouseDelta.x;
        menuOffset.y += GetIO().MouseDelta.y;
    } else {
        menuDragging = false;
    }
    const float centerX = size.x * .5f - (panel ? (sideWidth() + sideGap) * .5f : 0);
    const float expectedWidth = std::min(448.f, size.x - 10);
    const float groupExtra = panel ? sideWidth() + sideGap : 0.f;
    const float left = std::clamp(centerX + menuOffset.x - expectedWidth * .5f, 4.f,
                                 std::max(4.f, size.x - expectedWidth - groupExtra - 4));
    const float upper = std::clamp(size.y * .5f + menuOffset.y - menuMeasured.y * .5f, 4.f,
                                  std::max(4.f, size.y - menuMeasured.y - 4));
    menuOffset = {left + expectedWidth * .5f - centerX, upper + menuMeasured.y * .5f - size.y * .5f};
    SetNextWindowPos({centerX + menuOffset.x, size.y * .5f + menuOffset.y},
                     ImGuiCond_Always, {.5f, .5f});
    const bool tight = size.y < 522 || (enabled && f.status != 0 && size.y < 582);
    const float pad = tight ? 13.f : 20.f;
    PushStyleVar(ImGuiStyleVar_WindowPadding, {pad, tight ? 10.f : 16.f});
    PushStyleVar(ImGuiStyleVar_ItemSpacing, {8, tight ? 5.f : 8.f});
    PushStyleVar(ImGuiStyleVar_FramePadding, {12, tight ? 5.f : 7.f});
    SetNextWindowSizeConstraints({0, 0}, {size.x - 8, size.y - 10});
    SetNextWindowSize({std::min(448.f, size.x - 10), 0});
    Begin("###translator", &menu,
          ImGuiWindowFlags_NoScrollbar | ImGuiWindowFlags_NoScrollWithMouse | ImGuiWindowFlags_NoMove |
              ImGuiWindowFlags_NoTitleBar | ImGuiWindowFlags_NoResize | ImGuiWindowFlags_AlwaysAutoResize |
              ImGuiWindowFlags_NoSavedSettings);
    auto d = GetWindowDrawList();
    auto p = GetCursorScreenPos();
    float x = p.x, y = p.y, w = GetContentRegionAvail().x;
    const auto lilac = IM_COL32(170, 127, 255, 255);
    float top = y - GetStyle().WindowPadding.y;
    float h = GetFrameHeight();
    float bottom = y + h + (tight ? 8 : 13);
    // The title wash stays inside the window. Leave room for the language and close controls.
    d->AddRectFilledMultiColor({x - pad, top}, {x + w + pad, bottom}, IM_COL32(93, 56, 162, 100),
                               IM_COL32(51, 30, 95, 85), IM_COL32(45, 28, 82, 70), IM_COL32(79, 45, 138, 70));
    d->AddLine({x - pad, bottom}, {x + w + pad, bottom}, IM_COL32(161, 116, 227, 75));
    const float mid = std::round((top + bottom) * .5f);
    if (moveTest == 0) {movePoint = {x + 40, mid}; moveStart = menuOffset;}
    const float titleMid = mid - 8.f;
    d->AddRectFilled({x, mid - 13}, {x + 24, mid + 5}, lilac, 6);
    d->AddTriangleFilled({x + 4, mid + 3}, {x + 4, mid + 10}, {x + 12, mid + 3}, lilac);
    d->AddRectFilled({x + 11, mid - 5}, {x + 32, mid + 12}, IM_COL32(111, 65, 215, 255), 5);
    for (int i = 0; i < 3; i++)
        d->AddCircleFilled({x + 17 + 4.5f * i, mid + 3.5f}, 1.3f, IM_COL32_WHITE);
    // Center both faces on their visible capital height, independent of
    // the font's line spacing. The icon and controls center on the pair.
    const auto cap = heading->FindGlyph('M');
    const float titleY = std::round(titleMid - (cap->Y0 + cap->Y1) * .5f);
    d->AddText(heading, heading->FontSize, {x + 42, titleY}, IM_COL32_WHITE, productName);
    const auto credit = GetFont()->FindGlyph('b');
    d->AddText({x + 42, std::round(mid + 8 - (credit->Y0 + credit->Y1) * .5f)},
               IM_COL32(183, 162, 217, 255), "by moreveal");
    constexpr float localeWidth = 80;
    const float headerControls = 26 + 32 + localeWidth + 26 + 4 * GetStyle().ItemSpacing.x;
    {
        constexpr char version[] = "2.5";
        // Center the visible digits, excluding the font's outer side bearings.
        const auto font = GetFont();
        const float scale = GetFontSize() / font->FontSize;
        const auto first = font->FindGlyph(version[0]);
        const auto last = font->FindGlyph(version[sizeof(version) - 2]);
        const float left = std::round(first->X0 * scale);
        const float right = std::round(font->CalcTextSizeA(GetFontSize(), FLT_MAX, 0, version).x -
                                       (last->AdvanceX - last->X1) * scale);
        const float titleWidth = heading->CalcTextSizeA(heading->FontSize, FLT_MAX, 0, productName).x;
        const float badge = std::round(x + 50 + titleWidth);
        constexpr float inset = 6;
        const float end = badge + right - left + 2 * inset;
        if (end < x + w - headerControls) {
            const ImVec2 min{badge, titleMid - 9}, max{end, titleMid + 9};
            d->AddRectFilled(min, max, IM_COL32(133, 87, 214, 72), 6);
            d->AddRect(min, max, IM_COL32(193, 159, 255, 80), 6);
            const float textY = std::round(titleMid - (last->Y0 + last->Y1) * scale * .5f);
            d->AddText({badge + inset - left, textY}, IM_COL32(221, 202, 255, 255), version);
        }
    }
    SetCursorScreenPos({x, top});
    InvisibleButton("##move-settings", {w - headerControls, bottom - top});
    menuDragging = IsItemActive() && GetIO().MouseDown[0];
    SetCursorScreenPos({x + w - headerControls + GetStyle().ItemSpacing.x, mid - 12});
    auto eye = GetCursorScreenPos();
    const bool canHover = (f.flags >> 16 & 32) != 0;
    BeginDisabled(!canHover);
    if (InvisibleButton("##original", {26, 24}))
        options ^= 32;
    centeredIcon(d, {eye.x + 13, mid}, options & 32 ? 0xe890 : 0xed1a,
                 IsItemHovered() ? IM_COL32_WHITE : GetColorU32(options & 32 ? accent : muted));
    EndDisabled();
    if (!canHover)
        featureTip(32, false, false, nullptr);
    else if (IsItemHovered())
        SetTooltip("%s", options & 32
            ? tr("Оригинал при наведении включён. Нажмите, чтобы выключить.",
                 "Original on hover is on. Click to turn it off.",
                 "Оригінал при наведенні увімкнено. Натисніть, щоб вимкнути.", "悬停显示原文已开启，点击关闭。")
            : tr("Показывать оригинал при наведении", "Show original on hover",
                 "Показувати оригінал при наведенні", "悬停显示原文"));
    SameLine(0, 8);
    SetCursorPosY(mid - GetWindowPos().y - 12);
    if (enabled)
        options |= 16;
    else
        options &= ~16u;
    toggleRow("##power", 16, 32);
    if (resumeProbe.check)
        resumeProbe.remember(resumeProbe.power);
    if (hoverTip(0))
        showTip(0, enabled ? tr("Выключить перевод", "Turn off translation", "Вимкнути переклад", "关闭翻译")
                           : tr("Перевод на паузе. Нажмите, чтобы включить.",
                                "Translation is paused. Click to enable it.",
                                "Переклад призупинено. Натисніть, щоб увімкнути.", "翻译已暂停。点击启用。"));
    enabled = (options & 16) != 0;
    options &= ~16u;
    SameLine();
    SetCursorPosY(mid - GetWindowPos().y - h * .5f);
    pick("##locale", locale, locales, IM_ARRAYSIZE(locales), localeWidth);
    if (IsItemHovered() && BeginTooltip()) {
        PushTextWrapPos(GetFontSize() * 19);
        TextUnformatted(localeHelp());
        PopTextWrapPos();
        EndTooltip();
    }
    SameLine();
    if (InvisibleButton("##close", {26, h}))
        menu = false;
    auto c = IsItemHovered() ? IM_COL32_WHITE : GetColorU32(muted);
    for (float k : {-5.f, 5.f})
        d->AddLine({x + w - 18, mid - k}, {x + w - 8, mid + k}, c, 1.7f);
    SetCursorPosY(bottom - GetWindowPos().y + (tight ? 8 : 14));
    float half = (w - 48) * .5f;
    TextColored(muted, "%s", tr("Язык сервера", "Server language", "Мова сервера", "服务器语言"));
    SameLine(pad + half + 48);
    TextColored(muted, "%s", tr("Ваш язык", "Your language", "Ваша мова", "你的语言"));
    if (!testDestination && scrollTest >= 0 && scrollTest < 4)
        scrollPoint = {GetCursorScreenPos().x + 30, GetCursorScreenPos().y + 12};
    if (autoStep >= 0)
        sourcePoint = {GetCursorScreenPos().x + 30, GetCursorScreenPos().y + 12};
    const unsigned sourceState = options & sourceMask;
    const char *autoLabel = tr("Автоматически", "Automatic", "Автоматично", "自动识别");
    const int shown = sourceState & sameLanguage ? dst : src;
    int nextSource = sourceState & (automatic | learning) ? -1 : shown;
    const char *preview = sourceState == learning ? autoLabel
                        : sourceState & automatic ? languages[textLocale][shown] : nullptr;
    if (pick("##src", nextSource, languages[textLocale], languageCount, half, autoLabel, preview)) {
        options &= ~sourceMask;
        if (nextSource < 0) {
            options |= learning;
            enabled = true;
        } else {
            if (nextSource == dst && sourceState)
                options |= sameLanguage;
            else
                selectLanguage(src, dst, nextSource);
            enabled = true;
        }
    }
    SameLine();
    auto a = GetCursorScreenPos();
    const bool canSwap = !(options & (learning | sameLanguage));
    BeginDisabled(!canSwap);
    if (InvisibleButton("##swap", {32, h})) {
        options &= ~sourceMask;
        std::swap(src, dst);
        enabled = true;
    }
    float glow = ease(GetID("swapGlow"), IsItemHovered());
    d->AddCircleFilled({a.x + 16, a.y + h * .5f}, h * .5f, IM_COL32(147, 92, 241, int(35 + 70 * glow)));
    if (hoverTip(1))
        showTip(1, tr("Поменять языки местами", "Swap languages", "Поміняти мови місцями", "交换语言"));
    auto col = !canSwap ? GetColorU32(muted) : IsItemHovered() ? IM_COL32_WHITE : lilac;
    for (float k : {1.f, -1.f}) {
        float r = a.x + 16 + (7 + glow * 2) * k, t = a.y + h * .5f - 4 * k;
        d->AddLine({r - 14 * k, t}, {r, t}, col, 1.7f);
        d->AddLine({r - 4 * k, t - 4 * k}, {r, t}, col, 1.7f);
    }
    EndDisabled();
    SameLine();
    if (testDestination && scrollTest >= 0 && scrollTest < 4)
        scrollPoint = {GetCursorScreenPos().x + 30, GetCursorScreenPos().y + 12};
    int nextDestination = dst;
    if (pick("##dst", nextDestination, languages[textLocale], languageCount, half)) {
        if ((sourceState & sameLanguage) && nextDestination != dst) {
            src = dst;
            dst = nextDestination;
            options &= ~sameLanguage;
        } else {
            if (sourceState == automatic && nextDestination == src)
                options |= sameLanguage;
            selectLanguage(dst, src, nextDestination);
        }
        enabled = true;
    }
    SetCursorPosY(GetCursorPosY() + (tight ? 3 : 4));
    online_hub(&hub,false);
    entryCount = online_entries(entries,IM_ARRAYSIZE(entries));
    const float buttonWidth = std::floor((w-GetStyle().ItemSpacing.x)*.5f);
    if (navigationButton("##connections",hubTitle(),book::Icon::Connections,
                         buttonWidth,h+6,panel)) {
        panel = !panel;
        if (panel) {
            hubPanel = true;
            online_form(provider,&form,0);
        }
    }
    if (hoverTip(2))
        showTip(2,tr("Управление сервисами перевода","Manage translation services",
                     "Керування сервісами перекладу","管理翻译服务"));
    SameLine();
    if (navigationButton("##dictionary",tr("Словарь","Dictionary","Словник","词典"),book::Icon::Book,
                         buttonWidth,h+6)) {
        panel = false;
        book::state.open = true;
        book::state.profile = f.profile;
    }
    if (IsItemHovered(ImGuiHoveredFlags_DelayNormal))
        SetTooltip("%s %u",tr("Команд на этом сервере —","Commands on this server —",
            "Команд на цьому сервері —","此服务器的命令数"),dictionary_count(f.profile));
    const float gap = tight ? 18 : 32, cell = (w - gap) * .5f;
    auto section = [&](const char *title, bool outgoing) {
        if (!tight)
            SetCursorPosY(GetCursorPosY() + 4);
        auto at = GetCursorScreenPos();
        auto tint = GetColorU32(accent);
        float ax = at.x + 8, ay = at.y + 11, sign = outgoing ? -1.f : 1.f;
        d->AddLine({ax, ay - 6 * sign}, {ax, ay + 6 * sign}, tint, 1.8f);
        for (float k : {-1.f, 1.f})
            d->AddLine({ax + 5 * k, ay + sign}, {ax, ay + 6 * sign}, tint, 1.8f);
        d->AddText({at.x + 22, at.y + 2}, tint, title);
        auto server = (options & learning) ? "…" : codes[(options & sameLanguage) ? dst : src];
        auto from = outgoing ? codes[dst] : server, to = outgoing ? server : codes[dst];
        float end = at.x + w - CalcTextSize(to).x;
        float right = end - 28 - CalcTextSize(from).x;
        d->AddText({right, at.y + 2}, GetColorU32(muted), from);
        d->AddText({end, at.y + 2}, GetColorU32(muted), to);
        d->AddLine({end - 20, ay}, {end - 8, ay}, tint, 1.5f);
        for (float k : {-1.f, 1.f})
            d->AddLine({end - 12, ay + 4 * k}, {end - 8, ay}, tint, 1.5f);
        d->AddLine({at.x + 34 + CalcTextSize(title).x, ay}, {right - 12, ay},
                   GetColorU32(ImGuiCol_Separator));
        Dummy({w, 21});
    };
    auto feature = [&](const char *label, unsigned bit, int path, const char *help) {
        const bool available = (f.flags >> 16 & bit) != 0;
        BeginDisabled(!available);
        PushID(int(bit));
        auto origin = GetCursorScreenPos();
        if (InvisibleButton("##label", {cell - 62, 24}))
            options ^= bit;
        if (resumeProbe.check && bit == 4)
            resumeProbe.remember(resumeProbe.bubble);
        d->AddText({origin.x, origin.y + 3},
                   GetColorU32(available ? ImGuiCol_Text : ImGuiCol_TextDisabled), label);
        EndDisabled();
        featureTip(bit, available, false, help);
        SameLine(0, 2);
        pathSettings(label, unsigned(path));
        SameLine(0, 4);
        BeginDisabled(!available);
        toggleRow(nullptr, bit, 32, nullptr, available);
        if (resumeProbe.check && bit == 8)
            resumeProbe.remember(resumeProbe.label);
        EndDisabled();
        featureTip(bit, available, true, help);
        PopID();
    };
    section(tr("Входящие сообщения", "Incoming translation", "Переклад із сервера", "接收时翻译"), false);
    feature(tr("Сообщения в чате", "Chat messages", "Чат сервера", "聊天消息"), 1, 0,
            tr("Переводить сообщения игроков и сервера.", "Translate player and server messages.",
               "Перекладати повідомлення гравців і сервера.", "翻译玩家和服务器的消息。"));
    SameLine(pad + cell + gap);
    feature(tr("Текст диалогов", "Dialog text", "Текст діалогів", "对话文本"), 2, 1,
            tr("Переводить текст, который сервер показывает в диалоговых окнах.",
               "Translate text in server dialogs.", "Перекладати текст у вікнах сервера.", "翻译服务器对话框中的文字。"));
    feature(tr("Над игроками", "Chat bubbles", "Над гравцями", "聊天气泡"), 4, 2,
            tr("Переводить фразы, которые появляются над головой игрока.", "Translate speech above players.",
               "Перекладати репліки над головою гравця.", "翻译玩家头顶的气泡消息。"));
    SameLine(pad + cell + gap);
    feature(tr("3D-надписи", "3D labels", "3D-написи", "3D 标识"), 8, 3,
            tr("Переводить надписи у зданий, машин и других объектов.",
               "Translate labels near buildings and vehicles.", "Перекладати написи біля будівель і машин.", "翻译建筑物和载具旁的标识文字。"));
    feature(tr("Текст на экране", "On-screen text", "Текст на екрані", "屏幕文字"), screenTextOff, 4,
            tr("Переводить текст в TextDraw, GameText и классических меню SA-MP. Если в шрифте GTA нет нужных символов, останется исходный текст.",
               "Translate text in TextDraws, GameText and classic SA-MP menus. If the GTA font lacks the required characters, the original text stays visible.",
               "Перекладати текст у TextDraw, GameText і класичних меню SA-MP. Якщо у шрифті GTA немає потрібних символів, залишиться оригінальний текст.", "翻译 TextDraw、GameText 和经典 SA-MP 菜单中的文字。如果 GTA 字体不包含所需字符，将保留原文。"));
    SameLine(pad + cell + gap);
    feature(tr("CEF-интерфейсы", "CEF interfaces", "CEF-інтерфейси", "CEF 界面"), cefTextOff, 5,
            tr("Переводить текст веб-интерфейсов в кастомных лаунчерах. Совместимость зависит от реализации CEF: работа поддерживается не во всех сборках.",
               "Translate text in web interfaces used by custom launchers. Compatibility depends on the CEF implementation. Support varies between game builds.",
               "Перекладати текст вебінтерфейсів у кастомних лаунчерах. Сумісність залежить від реалізації CEF: підтримуються не всі збірки.", "翻译自定义启动器中的网页界面文字。兼容性取决于 CEF 实现，不同游戏版本支持程度不同。"));
    feature(tr("На объектах", "Object text", "На об’єктах", "物体文字"), objectText, 8,
            tr("Переводить текст на вывесках, табличках и других объектах. Надписи на картинках останутся без изменений.",
               "Translate text on signs and other objects. Text embedded in images stays unchanged.",
               "Перекладати текст на вивісках, табличках та інших об’єктах. Написи на зображеннях залишаться без змін.",
               "翻译招牌、告示牌等物体上的文字。图片中的文字保持不变。"));
    SameLine(pad + cell + gap);
    diskCache::link(cell);
    section(tr("Перевод при отправке", "Outgoing translation", "Переклад перед надсиланням", "发送时翻译"), true);
    feature(tr("Сообщения в чат", "My chat messages", "Надсилання в чат", "我的聊天消息"), 256, 6,
            tr("Enter — отправить перевод\nRShift+Enter — отправить без перевода",
               "Enter — send translation\nRShift+Enter — send original",
               "Enter — надіслати переклад\nRShift+Enter — надіслати оригінал", "Enter — 发送译文\nRShift+Enter — 发送原文"));
    SameLine(pad + cell + gap);
    feature(tr("Ответы в диалоги", "Dialog replies", "Відповіді в діалогах", "对话回复"), 512, 7,
            tr("Переводить введённый ответ на язык сервера. Пароли не переводятся.",
               "Translate text you type in server dialogs. Password fields are skipped.",
               "Перекладати текст, який ви вводите у вікнах сервера. Поля паролів пропускаються.", "翻译你在服务器对话框中输入的内容，密码字段会跳过。"));
    choice = route();
    if (oldSrc != src || oldDst != dst || oldEnabled != enabled || oldLocale != locale ||
        oldOptions != options) {
        apply_settings(choice, (enabled ? 0 : 16) | (options & optionMask) | (unsigned(locale) << 6), f.profile);
    }
    if (enabled && choice == f.mode && f.status != 0) {
        Separator();
        if (f.status < 0) {
            TextColored(muted, "%s",
                        tr("Не удалось загрузить модель", "Download failed", "Помилка завантаження", "下载失败"));
            SameLine();
            if (Button(tr("Повторить", "Retry", "Повторити", "重试")))
                apply_settings(choice, (options & optionMask) | (unsigned(locale) << 6), f.profile);
        } else {
            bool reverse = f.status > 128;
            int progress = f.status - (reverse ? 128 : 0) - 2;
            auto label = reverse ? tr("Перевод на язык сервера", "Reply model", "Модель для відповідей", "回复模型")
                                 : tr("Перевод на ваш язык", "Language model", "Мовна модель", "语言模型");
            TextColored(muted, "%s", label);
            if (progress >= 0) {
                SameLine(GetWindowWidth() - 54);
                TextColored(accent, "%d%%", progress);
                ProgressBar(progress / 100.f, {-1, 5}, "");
            } else {
                SameLine();
                TextColored(accent, "%s", tr("Подготовка…", "Preparing…", "Підготовка…", "准备中…"));
            }
        }
    }
    menuMeasured = GetWindowSize();
    End();
    PopStyleVar(3);
    if (panel && menu)
        modelPanel();
}
// Match unchanged words across arbitrary revisions, including insertions
// before an already displayed suffix. Recompute only on a changed snapshot.
struct LiveWords {
    struct Word {
        std::string value;
        ULONGLONG born;
    };
    std::vector<Word> words;
    std::string snapshot;
    bool update(const std::string &value, ULONGLONG now) {
        if (snapshot == value)
            return !words.empty();
        snapshot = value;
        std::vector<Word> next;
        size_t start = 0;
        while (start < value.size()) {
            auto end = value.find(' ', start);
            if (end == std::string::npos)
                end = value.size();
            if (end == start || next.size() >= 96) {
                words.clear();
                return false;
            }
            next.push_back({value.substr(start, end - start), now});
            start = end + 1;
        }
        unsigned char lengths[97][97]{};
        for (size_t i = 1; i <= words.size(); i++)
            for (size_t j = 1; j <= next.size(); j++)
                lengths[i][j] = words[i - 1].value == next[j - 1].value
                                    ? lengths[i - 1][j - 1] + 1
                                    : std::max(lengths[i - 1][j], lengths[i][j - 1]);
        size_t i = words.size(), j = next.size();
        while (i && j) {
            if (words[i - 1].value == next[j - 1].value) {
                next[j - 1].born = words[i - 1].born;
                --i;
                --j;
            } else if (lengths[i - 1][j] > lengths[i][j - 1])
                --i;
            else
                --j;
        }
        words = std::move(next);
        return !words.empty();
    }
    float layout(float limit, ImDrawList *d = nullptr, ImVec2 origin = {}) {
        using namespace ImGui;
        float x = 0, y = 0, space = CalcTextSize(" ").x;
        auto now = GetTickCount64();
        for (const auto &word : words) {
            auto text = word.value.c_str();
            float w = CalcTextSize(text).x;
            if (w > limit)
                return 0;
            if (x + w > limit) {
                x = 0;
                y += GetTextLineHeight();
            }
            if (d) {
                float fade = std::min(1.f, float(now - word.born) / 260.f);
                float rise = (1 - fade) * (1 - fade);
                auto ink = IM_COL32(int(198 + 45 * fade), int(166 + 73 * fade), 255, int(214 + 41 * fade));
                d->AddText({origin.x + x, origin.y + y + 2 * rise}, ink, text);
            }
            x += w + space;
        }
        return y + GetTextLineHeight();
    }
};
LiveWords live;
bool testRevisions() {
    LiveWords words;
    words.update("Where can I get a car?", 10);
    words.update("Where can I rent a car?", 20);
    if (words.words.size() != 6)
        return false;
    for (size_t i = 0; i < 6; i++)
        if (words.words[i].born != (i == 3 ? 20 : 10))
            return false;
    words.update("Can I rent a car?", 30);
    if (words.words.size() != 5 || words.words[2].born != 20 || words.words[4].born != 10)
        return false;
    words.update("서울 역", 40);
    words.update("서울 중앙 역", 50);
    return words.words.size() == 3 && words.words[1].born == 50 && words.words[2].born == 40;
}
// Keep passive overlays in the free strip beside the settings panel.
float overlaySpace() {
    if (!menu)
        return 0.f;
    float occupied = panel ? (compactPanel() ? 348.f : 448.f + sideGap + sideWidth()) : 448.f;
    float room = (ImGui::GetIO().DisplaySize.x - occupied) * .5f - 12.f;
    return room >= 132.f ? room : 0.f;
}
ImVec2 draftPosition(const DraftHint &anchor, float scale, ImVec2 screen, float width, float height, float room) {
    float x = anchor.x / scale;
    float y = anchor.y / scale;
    if (anchor.dialog) {
        const auto &panel = anchor.panel;
        if (!IsRectEmpty(&panel)) {
            x = (panel.left + panel.right) / (2 * scale) - width * .5f;
            y = panel.bottom / scale + 8;
            if (y + height > screen.y - 6) {
                const float above = panel.top / scale - height - 8;
                if (above >= 6)
                    y = above;
                else if (panel.left / scale >= width + 14)
                    x = panel.left / scale - width - 8;
                else if (panel.right / scale + width + 14 <= (room ? room + 12 : screen.x))
                    x = panel.right / scale + 8;
                else if (panel.top > screen.y * scale - panel.bottom)
                    y = above;
            }
        } else {
            x += (anchor.width / scale - width) * .5f;
            y += 52;
        }
    }
    return {std::clamp(x, 6.f, std::max(6.f, (room ? room + 12.f : screen.x) - width - 6)),
            std::clamp(y, 6.f, std::max(6.f, screen.y - height - 6))};
}

void draftBar(float scaleX, float scaleY, float scale) {
    using namespace ImGui;
    auto screen = GetIO().DisplaySize;
    float width = std::min(screen.x - 12, std::clamp(float(hint.width) / scale, hint.dialog ? 160.f : 230.f, 560.f));
    const auto room = overlaySpace();
    if (room)
        width = std::min(width, room);
    auto msg =
        hint.state == -2
            ? tr("Ответ слишком длинный для этого диалога", "Reply does not fit", "Відповідь не вміщується", "回复超出长度限制")
        : hint.state < 0 ? tr("Не удалось перевести", "Translation unavailable", "Не вдалося перекласти", "翻译不可用")
        : hint.state == 2 && hint.text.empty() ? tr("Enter — перевести и отправить", "Enter to translate and send", "Enter — перекласти й надіслати", "按 Enter 翻译并发送")
        : hint.state == 3 && hint.text.empty() ? tr("Продолжение", "Next part", "Продовження", "下一部分")
                                               : hint.text.c_str();
    bool animated = (hint.state == 1 || hint.state == 2) && !hint.text.empty();
    if (!animated)
        live = {};
    const float textWidth = width - (menu ? 32.f : 60.f);
    std::string visual;
    if (std::any_of(msg, msg + strlen(msg), [](unsigned char c) { return c >= 0xd6 && c <= 0xdb; })) {
        auto end = msg + strlen(msg);
        for (auto at = msg; at < end;) {
            auto next = GetFont()->CalcWordWrapPositionA(GetFontSize() / GetFont()->FontSize, at, end, textWidth);
            if (next <= at)
                next = at + 1;
            while (next < end && (*next & 0xc0) == 0x80)
                ++next;
            auto row = visualLine(at, int(next - at));
            if (!visual.empty())
                visual += '\n';
            visual += row.empty() ? std::string(at, next) : row;
            at = next;
        }
        msg = visual.c_str();
        animated = false;
    }
    float lineHeight = animated && live.update(hint.text, GetTickCount64()) ? live.layout(textWidth) : 0;
    float body =
        std::max(32.f, (lineHeight ? lineHeight : CalcTextSize(msg, nullptr, false, textWidth).y) + 15);
    const char *keys = tr("Enter — перевод     RShift+Enter — без перевода",
                          "Enter  —  translation     RShift+Enter  —  original",
                          "Enter  —  переклад     RShift+Enter  —  без перекладу", "Enter  —  发送译文     RShift+Enter  —  发送原文");
    if (hint.state < 0)
        keys = tr("RShift+Enter  —  без перевода", "RShift+Enter  —  original", "RShift+Enter  —  без перекладу", "RShift+Enter  —  原文");
    if (hint.state == 3)
        keys = tr("Enter — отправить исправленный текст", "Enter — send edited text",
                  "Enter — надіслати виправлений текст", "Enter — 发送编辑后的文本");
    if (hint.lengthError)
        keys = tr("Не отправлено. Перевод не помещается в поле чата.", "Not sent. The translation exceeds the chat input limit.",
                  "Не надіслано. Переклад не вміщується в поле чату.", "未发送。译文超出聊天输入框的长度限制。");
    if (hint.encodingError)
        keys = tr("Не отправлено. Кодировка сервера не поддерживает часть символов. Измените текст.",
                  "Not sent. The server encoding cannot represent some characters. Edit the text.",
                  "Не надіслано. Кодування сервера не підтримує деякі символи. Змініть текст.",
                  "未发送。服务器编码不支持部分字符。请修改文本。");
    bool showKeys = !menu && (hint.encodingError || hint.lengthError || (!hint.dialog && hint.canSubmit));
    float height = body + (showKeys ? CalcTextSize(keys, nullptr, false, width - 24).y + 5 : 0);
    auto position = draftPosition(hint, scale, screen, width, height, room);
    float x = position.x, y = position.y;
    SetNextWindowPos({x, y});
    SetNextWindowSize({width, height});
    PushStyleVar(ImGuiStyleVar_WindowPadding, {0, 0});
    Begin("##draft", nullptr,
          ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoSavedSettings | ImGuiWindowFlags_NoMove |
              ImGuiWindowFlags_NoFocusOnAppearing | ImGuiWindowFlags_NoNav |
              ImGuiWindowFlags_NoBringToFrontOnFocus | (menu ? ImGuiWindowFlags_NoInputs : 0));
    auto d = GetWindowDrawList();
    if (showKeys)
        d->AddText(GetFont(), GetFontSize(), {x + 12, y + body - 1}, GetColorU32(muted), keys, nullptr,
                   width - 24);
    float cy = y + body * .5f;
    float age = float(GetTickCount64() - hint.since);
    float t = std::min(1.f, age / 145.f);
    const auto ink = IM_COL32(184, 148, 255, 255);
    if (hint.state == 1 && hint.text.empty()) {
        for (int i = 0; i < 5; i++) {
            float h = 2 + 5 * (.5f + .5f * std::sin(age * .013f - i * .93f));
            d->AddRectFilled({x + 12 + 4 * i, cy - h}, {x + 14 + 4 * i, cy + h}, ink, 1);
        }
        float start = x + 42, len = width - 59;
        for (int j = 0; j < 64; j++) {
            float b = (j / 64.f - std::fmod(age / 1050.f, 1.4f) + .2f) * 6;
            int a = 33 + int(100 * std::exp(-b * b));
            d->AddRectFilled({start + len * j / 64, cy - 2}, {start + len * (j + 1) / 64, cy + 2},
                             IM_COL32(177, 134, 255, a));
        }
    } else {
        d->AddRectFilled({x + 9, y + 8}, {x + 12, y + body - 8}, ink, 2);
        if (hint.state == 1) {
            for (int i = 0; i < 3; i++)
                d->AddCircleFilled({x + width - 27 + 6 * i, cy}, 1.7f,
                                   IM_COL32(194, 161, 255, int(155 + 90 * std::sin(age * .014f - i))));
        }
        if (lineHeight)
            live.layout(textWidth, d, {x + 21, y + 7});
        else
            d->AddText(GetFont(), GetFontSize(), {x + 21, y + 7 + 2 * (1 - t)},
                       IM_COL32(243, 239, 255, int(170 + 85 * t)), msg, nullptr, textWidth);
        if (hint.state == 2 && !menu && hint.canEdit) {
            SetCursorPos({width - 33, (body - 26) * .5f});
            InvisibleButton("##edit", {26, 26});
            auto tl = GetItemRectMin(), br = GetItemRectMax();
            editButton = {LONG(tl.x * scaleX), LONG(tl.y * scaleY), LONG(br.x * scaleX), LONG(br.y * scaleY)};
            bool hovered = IsItemHovered();
            float px = x + width - 20;
            d->AddRectFilled({px - 12, cy - 12}, {px + 12, cy + 12},
                             hovered ? IM_COL32(104, 67, 177, 255) : IM_COL32(54, 41, 81, 255), 6);
            const float top = cy - 5 - ease(GetID("lift"), hovered) * 1.5f;
            d->AddLine({px, cy + 6}, {px, top}, ink, 2);
            for (float dx : {-5.f, 5.f})
                d->AddLine({px + dx, top + 5}, {px, top}, ink, 2);
            if (hovered) {
                BeginTooltip();
                TextUnformatted(tr("Перенести перевод в строку ввода", "Move translation to the input field",
                                   "Перенести переклад у поле введення", "将译文移入输入框"));
                TextColored(muted, "%s",
                            tr("Отредактируйте текст и нажмите Enter.", "Edit the text and press Enter.",
                               "Відредагуйте текст і натисніть Enter.", "编辑文本后按 Enter。"));
                if (!hint.dialog)
                    TextColored(muted, "%s",
                                tr("RShift+Enter — отправить без перевода.",
                                   "RShift+Enter sends the text as typed.",
                                   "RShift+Enter надішле текст без перекладу.", "RShift+Enter 按原样发送。"));
                EndTooltip();
            }
        }
    }
    End();
    PopStyleVar();
}
// One device can finish several scenes per frame, including a cached chat
// texture with the same dimensions as the screen. Only draw on the output
// surface. The fixture owns its explicit capture target until EndScene.
bool onOutput(IDirect3DDevice9 *d, IDirect3DSurface9 *previewTarget) {
    IDirect3DSurface9 *active = nullptr, *back = nullptr;
    if (FAILED(d->GetRenderTarget(0, &active)) || !active) return false;
    const bool match = previewTarget ? active == previewTarget :
        SUCCEEDED(d->GetBackBuffer(0, 0, D3DBACKBUFFER_TYPE_MONO, &back)) && active == back;
    if (back) back->Release();
    active->Release();
    return match;
}

using EndSceneFn = HRESULT(WINAPI *)(IDirect3DDevice9 *);
void *nextScene = nullptr;
void *sceneTarget = nullptr;
struct OverlayPass {
    ImDrawData *draw = nullptr;
    IDirect3DSurface9 *previewTarget = nullptr;
    bool original = false;
    bool awaitingScene = false;
    bool atPresent = false;
};
thread_local OverlayPass pendingOverlay;
thread_local bool lateFrame = false;
thread_local IDirect3DDevice9 *presentDevice = nullptr;
thread_local ULONGLONG lastPresent = 0;
thread_local ULONGLONG retryPresent = 0;
// Present can run while a peer still has a cache texture bound. Draw on the
// primary back buffer only, restoring the peer's target and viewport afterwards.
struct OutputTarget {
    IDirect3DDevice9 *device;
    IDirect3DSurface9 *previous = nullptr, *back = nullptr, *depth = nullptr;
    D3DVIEWPORT9 viewport{};
    RECT scissor{};
    bool switched = false;
    bool bind() {
        if (FAILED(device->GetRenderTarget(0, &previous)) || !previous ||
            FAILED(device->GetBackBuffer(0, 0, D3DBACKBUFFER_TYPE_MONO, &back)) || !back)
            return false;
        if (previous == back) return true;
        if (FAILED(device->GetViewport(&viewport)) || FAILED(device->GetScissorRect(&scissor)))
            return false;
        const HRESULT result = device->GetDepthStencilSurface(&depth);
        if (FAILED(result) && result != D3DERR_NOTFOUND) return false;
        if (depth && FAILED(device->SetDepthStencilSurface(nullptr))) return false;
        switched = true;
        return SUCCEEDED(device->SetRenderTarget(0, back));
    }
    ~OutputTarget() {
        if (switched) {
            device->SetRenderTarget(0, previous);
            if (depth) device->SetDepthStencilSurface(depth);
            device->SetViewport(&viewport);
            device->SetScissorRect(&scissor);
        }
        if (previous) previous->Release();
        if (back) back->Release();
        if (depth) depth->Release();
    }
};
void submitOverlay(const OverlayPass &pass, unsigned stage) {
    auto previous = ImGui::GetCurrentContext();
    ImGui::SetCurrentContext(ctx);
    ImGui_ImplDX9_RenderDrawData(pass.draw);
    ImGui::SetCurrentContext(previous);
    lateFrame = true;
    ui_overlay_event(stage);
    if (pass.original) chat_event(2048);
}
void finishOverlay(IDirect3DDevice9 *d) {
    if (!onOutput(d, pendingOverlay.previewTarget)) {
        ui_overlay_event(1);
        return;
    }
    const auto pass = pendingOverlay;
    pendingOverlay = {};
    if (!pass.draw) return; // The direct fallback already submitted this frame.
    submitOverlay(pass, 2);
}
HRESULT WINAPI finishScene(IDirect3DDevice9 *d) {
    if (pendingOverlay.awaitingScene && !pendingOverlay.atPresent && d == device && ctx)
        finishOverlay(d);
    return reinterpret_cast<EndSceneFn>(nextScene)(d);
}
bool lateSupported(IDirect3DDevice9 *d){
    auto fn=(*reinterpret_cast<void ***>(d))[42];
    if(!sceneTarget){
        sceneTarget=fn;
        st_end_scene(fn,reinterpret_cast<void *>(&finishScene),&nextScene);
    }
    return nextScene && sceneTarget==fn;
}
ImVec2 originalPosition(ImVec2 cursor, ImVec2 screen, float width, float height) {
    constexpr float pad = 5.f;
    float y = cursor.y + 18.f;
    if (y + height > screen.y - pad)
        y = cursor.y - height - 8.f;
    return {std::clamp(cursor.x,pad,std::max(pad,screen.x-width-pad)),
            std::clamp(y,pad,std::max(pad,screen.y-height-pad))};
}
void tooltip(const Item &item){
    using namespace ImGui;

    if(item.original.empty())return;
    const auto screen=GetIO().DisplaySize;
    const float room = overlaySpace();
    const float limit=std::min(440.f, room ? room - 24.f : screen.x-48);
    auto font=GetFont();
    const float scale=GetFontSize()/font->FontSize;
    const char* text=item.original.data();
    const char* end=text+item.original.size();
    struct Row {size_t a,b;};
    std::vector<Row> rows;
    float content=104;
    for(auto at=text;at<end;){
        auto next=font->CalcWordWrapPositionA(scale,at,end,limit);
        if(next<=at)next=at+1;
        while(next<end && (*next&0xc0)==0x80)++next;
        rows.push_back({size_t(at-text),size_t(next-text)});
        content=std::max(content,font->CalcTextSizeA(GetFontSize(),FLT_MAX,0,at,next).x);
        at=next;
    }
    const float width=content+24, height=GetTextLineHeight()*(rows.size()+1)+21;
    SetNextWindowPos(originalPosition(GetIO().MousePos,screen,width,height));
    SetNextWindowSize({width,height});
    PushStyleVar(ImGuiStyleVar_WindowPadding,{11,8});
    PushStyleVar(ImGuiStyleVar_ItemSpacing,{4,4});
    Begin("##original",nullptr,ImGuiWindowFlags_NoBringToFrontOnFocus|ImGuiWindowFlags_NoDecoration|ImGuiWindowFlags_NoInputs|ImGuiWindowFlags_NoFocusOnAppearing|ImGuiWindowFlags_NoSavedSettings);
    TextColored(accent,"%s",tr("Оригинал","Original","Оригінал", "原文"));
    auto origin=GetCursorScreenPos();
    auto list=GetWindowDrawList();
    for(auto row:rows){
        float x0=origin.x;
        size_t offset=0;
        for(auto &[rgb,span]:item.source){
            const auto first=std::max(offset,row.a),last=std::min(offset+span.size(),row.b);
            offset+=span.size();
            if(last<=first)continue;
            auto tint=IM_COL32((rgb>>16)&255,(rgb>>8)&255,rgb&255,255);
            auto visual = visualLine(text + first, int(last - first));
            auto begin = visual.empty() ? text + first : visual.data();
            auto finish = visual.empty() ? text + last : begin + visual.size();
            list->AddText({x0,origin.y},tint,begin,finish);
            x0+=font->CalcTextSizeA(GetFontSize(),FLT_MAX,0,begin,finish).x;
        }
        origin.y+=GetTextLineHeight();
    }
    End();
    PopStyleVar(2);
}
} // namespace

bool testDraftPosition() {
    DraftHint anchor{};
    anchor.x = 600;
    anchor.y = 420;
    anchor.width = 480;
    anchor.dialog = true;
    anchor.panel = {580, 280, 1100, 500};
    for (float scale : {1.f, 1.5f, 2.f}) {
        for (float height : {32.f, 78.f}) {
            ImVec2 screen{1600 / scale, 900 / scale};
            float width = 400 / scale;
            auto at = draftPosition(anchor, scale, screen, width, height, 0);
            if (std::abs(at.x + width / 2 - 840 / scale) > .01f ||
                std::abs(at.y - (500 / scale + 8)) > .01f)
                return false;
            auto low = anchor;
            low.panel = {580, 610, 1100, 890};
            auto flipped = draftPosition(low, scale, screen, width, height, 0);
            if (flipped.y < 6 || flipped.y + height > 610 / scale - 7)
                return false;
        }
    }
    anchor.dialog = false;
    auto chat = draftPosition(anchor, 1, {1600, 900}, 480, 48, 0);
    const auto at = originalPosition({132,96},{800,600},248,60);
    const auto edge = originalPosition({796,590},{800,600},248,60);
    return chat.x == 600 && chat.y == 420 && at.x == 132 && at.y == 114 &&
           edge.x + 248 < 800 && edge.y + 60 < 590;
}

// Keep colors on the original typed spans while shaping the whole line.
static std::wstring coloredLine(const Item &item) {
    std::wstring text;
    unsigned previous = ~0u;
    for (const auto &part : item.parts) {
        if (previous != part.color) {
            wchar_t tag[9]{};
            swprintf_s(tag, L"{%06X}", part.color & 0xffffff);
            text += tag;
            previous = part.color;
        }
        text += part.text;
    }
    return text;
}

// Only the byte-based draw argument must fit the stock buffer and round-trip.
static std::string clientString(const std::wstring &text) {
    if (text.empty() || text.size() > 510)
        return {};
    char bytes[511]{};
    int n = WideCharToMultiByte(CP_ACP, 0, text.data(), int(text.size()), bytes, 510, nullptr, nullptr);
    if (!n)
        return {};
    wchar_t check[511]{};
    int m = MultiByteToWideChar(CP_ACP, 0, bytes, n, check, 511);
    if (m != int(text.size()) || text.compare(0, text.size(), check, m) != 0)
        return {};
    return {bytes, size_t(n)};
}
// Compare on the publishing thread. Service progress alone must not
// invalidate the native chat texture or clear the current hover geometry.
static unsigned chatVersion(const Frame *old, const Frame &next) {
    if (!old)
        return 1;
    const unsigned changed = old->version + 1;
    if (old->profile != next.profile || old->page != next.page ||
        old->external != next.external)
        return changed;
    for (size_t i = 0; i < next.entries.size(); ++i) {
        const auto &a = old->entries[i];
        const auto &b = next.entries[i];
        if (a.raw != b.raw || a.original != b.original || a.display != b.display ||
            a.native != b.native || a.source != b.source || a.parts.size() != b.parts.size())
            return changed;
        for (size_t j = 0; j < a.parts.size(); ++j)
            if (a.parts[j].color != b.parts[j].color || a.parts[j].text != b.parts[j].text)
                return changed;
    }
    return old->version;
}

extern "C" bool st_check_chat_version() {
    Frame before;
    before.version = 7;
    auto &line = before.entries[99];
    line.raw = line.original = "hello";
    line.display = "hola";
    line.parts.push_back({123, L"hola"});
    Frame after = before;
    after.status = 2;
    if (chatVersion(nullptr, after) != 1 || chatVersion(&before, after) != 7)
        return false;
    auto &item = after.entries[99];
    item.parts[0].color++;
    if (chatVersion(&before, after) != 8)
        return false;
    item = line;
    item.display = item.original;
    if (chatVersion(&before, after) != 8)
        return false;
    item = {};
    if (chatVersion(&before, after) != 8)
        return false;
    item = line;
    after.external = true;
    return chatVersion(&before, after) == 8;
}

extern "C" void st_publish(unsigned profile, int page, int mode, int status, unsigned flags, bool external, const Message *data,
                           unsigned count, unsigned codePage, int outgoingAlternative) {
    auto f = std::make_shared<Frame>();
    f->codePage = codePage;
    f->outgoingAlternative = outgoingAlternative;
    f->external = external;
    f->profile = profile;
    f->flags = flags;
    f->page = page;
    f->mode = mode;
    f->status = status;
    for (unsigned i = 0; i < count; i++) {
        auto &m = data[i];
        if (m.slot >= 100)
            continue;
        auto &e = f->entries[m.slot];
        e.raw.assign(m.raw, m.len);
        e.original = m.original;
        e.tagged = m.tagged;
        if (m.joined) e.joined = m.joined;
        size_t start = 0;
        for (auto span = m.spans; span[1] && start + span[1] <= e.original.size(); span += 2) {
            e.source.emplace_back(span[0], e.original.substr(start, span[1]));
            start += span[1];
        }
        e.display = m.display;
        for (unsigned j = 0; j < m.count; j++) {
            auto &r = m.runs[j];
            if (r.len > 0)
                e.parts.push_back({r.color, std::wstring(r.text, r.len)});
        }
        if (e.original != e.display) {
            auto line = coloredLine(e);
            e.native = clientString(line);
            if (std::any_of(line.begin(), line.end(), [](wchar_t c) { return c >= 128; }))
                e.colored = std::move(line);
        } else if (e.parts.size() > 1 && f->codePage != GetACP()) {
            e.colored = coloredLine(e);
        }
    }
    f->version = chatVersion(current().get(), *f);
    std::atomic_store(&latest, Snapshot(std::move(f)));
    // A replacement may stop scheduling the stock chat draw entirely.
    // Announce new documents even when there is no native frame signal.
    room::engine::advance();
}
Snapshot current() { return std::atomic_load(&latest); }
// A chat renderer may start another full-screen scene after ours. Consume
// the latest frame exactly once, after those scenes and before presentation.
void drawUiBeforePresent(IDirect3DDevice9 *d) {
    if (d != device || !ctx) return;
    presentDevice = d;
    lastPresent = GetTickCount64();
    if (!pendingOverlay.atPresent) return;
    const auto pass = pendingOverlay;
    pendingOverlay = {};
    if (!pass.draw) return;
    OutputTarget output{d};
    if (!output.bind() || FAILED(d->BeginScene())) {
        retryPresent = lastPresent + 5000;
        ui_overlay_event(5);
        return;
    }
    submitOverlay(pass, 4);
    d->EndScene();
}
// Only copy transforms while the device belongs to the current render call.
// The label scheduler never holds a device reference or alters its state.
extern "C" void label_view(const float *, const float *);
void lostUi() {
    label_view(nullptr, nullptr);
    pendingOverlay = {};
    presentDevice = nullptr;
    retryPresent = 0;
    if (ctx && device) {
        ImGui::SetCurrentContext(ctx);
        invalidateUiObjects();
    }
}
bool renderUi(IDirect3DDevice9 *d, const Frame &f, const Hit *hit, bool toggle, bool demo, int check,
              bool failFontLock, IDirect3DSurface9 *previewTarget, bool previewPresent) {
    using namespace ImGui;
    if (!demo && d && f.mode && (f.flags & 8) && !(f.flags & 16)) {
        D3DMATRIX view{}, projection{};
        if (SUCCEEDED(d->GetTransform(D3DTS_PROJECTION, &projection)) &&
            SUCCEEDED(d->GetTransform(D3DTS_VIEW, &view)))
            label_view(&view._11, &projection._11);
        else
            label_view(nullptr, nullptr);
    }
    const bool missedScene = pendingOverlay.awaitingScene && !pendingOverlay.atPresent && d == device;
    pendingOverlay = {};
    lateFrame=false;
    static unsigned menuProfile = 0;
    const bool escapeMenu = settingsCloseRequested.exchange(false);
    if (escapeMenu && !book::state.open) {
        if (diskCache::page.open) diskCache::back();
        else toggle = menu;
    }
    if (toggle)
        menu = !menu;
    const bool checkResume = check == 53 || check == 54;
    if (checkResume) {
        if (resumeProbe.check != check) {
            resumeProbe = {};
            resumeProbe.check = check;
        }
        menu = true;
        panel = false;
        menuOffset = {};
    } else {
        resumeProbe = {};
    }
    const bool switchChinese = check == 47;
    const bool restoreChinese = check == 48 || check == 49;
    if (toggle || (menu && menuProfile != f.profile) || (checkResume && resumeProbe.pass == 0) ||
        (switchChinese && chineseMenuTest < 0) ||
        restoreChinese) {
        book::close();
        diskCache::page = {};
        menuProfile = f.profile;
        SecureZeroMemory(&form, sizeof form);
        panel = false;
        choice = (demo && !check && !f.mode) ? 1 : f.mode;

        options = f.flags & optionMask;
        locale = (f.flags >> 6) & 3;
        enabled = choice != 0 && (!(f.flags & 16) || (f.flags & (1u << 31)));
        src = routes[choice].src;
        dst = routes[choice].dst;
    }
    // A decision may arrive while the player is looking at the picker.
    static unsigned previousSource = 0;
    const unsigned published = f.flags & sourceMask;
    static int previousMode = 0;
    if (menu && (published & automatic) && (options & (automatic | learning)) &&
        (previousSource != published || previousMode != f.mode)) {
        options = (options & ~sourceMask) | published;
        choice = f.mode;
        src = routes[choice].src;
        dst = routes[choice].dst;
    }
    previousSource = published;
    previousMode = f.mode;
    if (!menu)
        locale = (f.flags >> 6) & 3;
    const bool checkBook = demo && ((check >= 60 && check <= 71) || check == 73);
    static int bookCase = 0, bookPass = 0;
    if (checkBook) {
        if (bookCase != check) {
            bookCase = check;
            bookPass = 0;
            book::state = {};
            book::state.open = check != 68;
            if (check == 62) strcpy_s(book::state.search,"/llenar");
            if (check == 65) strcpy_s(book::state.search,"/ll");
            if (check == 71) book::state.reset=book::Reset::Clear;
            if (check == 63) {
                book::openTranslation();
                book::state.from = 1;
                book::state.to = 0;
            }
            if (check == 68) {
                menuOffset = {};
                enabled = true;
                options = f.flags & optionMask;
                src = routes[1].src;
                dst = routes[1].dst;
            }
        }
        ++bookPass;
        menu = true;
        menuProfile = f.profile;
        panel = false;
        hint = {};
        locale = check == 60 || check == 73 ? englishLocale : 0;
    } else if (bookCase) {
        book::state = {};
        bookCase = 0;
    }
    const bool checkCache = demo && (check >= 74 && check <= 78);
    static int cacheCase = 0, cachePass = 0;
    if (checkCache) {
        if (cacheCase != check) {
            diskCache::page = {};
            diskCache::page.open = check != 74;
            diskCache::page.browse=check>=77;
            diskCache::page.saved=check==78;
            cachePass = 0;
        }
        ++cachePass;
        menu = true;
        panel = false;
        hint = {};
        menuProfile = f.profile;
        locale = check != 75 ? englishLocale : 0;
    } else if (cacheCase) diskCache::page = {};
    cacheCase = checkCache ? check : 0;
    settingsVisible.store(menu);
    updateWheel(menu);
    if (!hint.state)
        live = {};
    editButton = {};
    const bool showRoom = !demo && !hit && (f.flags & 32) && !(f.flags & 16) &&
                          !roomHover.item.original.empty() && !(GetAsyncKeyState(VK_RBUTTON) & 0x8000);
    const bool showReply = !demo && !menu && replyStatus != ReplyStatus::Idle &&
        (replyStatus == ReplyStatus::Translating || GetTickCount64() - replySince <
            (replyStatus == ReplyStatus::Sent ? 1300u : 4500u));
    UiGlyphs glyphs{selectedScripts(f.mode, check == 49 ? englishLocale : locale)};
    if (diskCache::browsing()) diskCache::includeGlyphs(glyphs);
    if (book::state.open) {
        book::refresh();
        for (const auto &row : book::state.rows) {
            glyphs.includeText(row.category);
            glyphs.includeText(row.description);
        }
        glyphs.includeText(book::state.description);
        glyphs.includeText(book::state.category);
        glyphs.includeText(book::state.search);
    }
    if (hint.state) {
        if (hint.state > 0)
            glyphs.includeText(hint.text);
    } else if (hit && hit->slot < f.entries.size())
        glyphs.includeText(f.entries[hit->slot].original);
    else if (showRoom)
        glyphs.includeText(roomHover.item.original);
    const bool rebuild = !ctx || d != device || !(loadedGlyphs == glyphs);
    if (!demo && !hit && !menu && !hint.state && !showRoom && !showReply) {
        // A route can change while the overlay is hidden. Drop unused
        // scripts now and defer reading the next fonts until needed.
        if (ctx && rebuild && ctx->IO.Fonts->IsBuilt()) {
            SetCurrentContext(ctx);
            if (device)
                invalidateUiObjects();
            ctx->IO.Fonts->Clear();
            loadedGlyphs = {};
        }
        return false;
    }
    auto skipUi = [] {
        settingsVisible.store(false);
        updateWheel(false);
        return false;
    };
    if (!d || d->TestCooperativeLevel() != D3D_OK) {
        lostUi();
        return skipUi();
    }
    D3DVIEWPORT9 vp{};
    D3DDEVICE_CREATION_PARAMETERS cp{};
    if (FAILED(d->GetViewport(&vp)) || FAILED(d->GetCreationParameters(&cp)) || vp.Width < 340 ||
        vp.Height < 270) {
        menu = false;
        return skipUi();
    }
    if (!ctx) {
        ctx = CreateContext();
        auto &io = GetIO();
        io.IniFilename = nullptr;
        io.LogFilename = nullptr;
        style();
    }
    SetCurrentContext(ctx);
    static int previousCheck = 0;
    if (check && check != previousCheck)
        ClosePopupsOverWindow(nullptr, false);
    previousCheck = check;
    auto &io = GetIO();
    if (rebuild || !io.Fonts->IsBuilt()) {
        if (device)
            invalidateUiObjects();
        if (!fonts(d, *io.Fonts, glyphs)) {
            io.Fonts->Clear();
            return skipUi();
        }
        loadedGlyphs = std::move(glyphs);
    }
    if (d != device) {
        if (device)
            ImGui_ImplDX9_Shutdown();
        if (!ImGui_ImplDX9_Init(d)) {
            device = nullptr;
            menu = false;
            return skipUi();
        }
        device = d;
    }
    if (!uploadFonts(*io.Fonts, demo && failFontLock))
        return skipUi();
    // A very small viewport scales the entire settings canvas and its hit targets together.
    // A short Connections panel still shares the canvas with all five switch rows.
    const float menuHeight = panel ? std::max(440.f, onlineHeight() + 12.f) : 440.f;
    const float scale = menu ? std::min({1.f, vp.Width / 464.f, vp.Height / menuHeight}) : 1.f;
    io.DisplaySize = {vp.Width / scale, vp.Height / scale};
    POINT p{};
    GetCursorPos(&p);
    ScreenToClient(cp.hFocusWindow, &p);
    RECT client{};
    GetClientRect(cp.hFocusWindow, &client);
    io.MousePos = {float(p.x) * io.DisplaySize.x / std::max(1L, client.right),
                   float(p.y) * io.DisplaySize.y / std::max(1L, client.bottom)};
    if (demo && check && hit)
        io.MousePos = {(hit->rect.left+22.f)/scale,(hit->rect.top+6.f)/scale};
    // A fullscreen device can lose its hardware cursor without losing SA-MP's input mode.
    // Keep the pointer in the same DX9 pass and coordinate space as the widgets.
    CURSORINFO ci{sizeof(CURSORINFO)};
    io.MouseDrawCursor = menu && !demo && GetForegroundWindow() == cp.hFocusWindow &&
                         (!GetCursorInfo(&ci) || !(ci.flags & CURSOR_SHOWING));
    io.MouseDown[0] = (menu || hint.state == 2) && GetForegroundWindow() == cp.hFocusWindow &&
                      (GetAsyncKeyState(VK_LBUTTON) & 0x8000);
    if (check == 16) {
        menu = true;
        panel = false;
        localeOpened = false;
        ++localeTest;
        hint = {};
        // Dismiss the previous language popup before testing the header.
        io.MousePos = localeTest < 3 ? ImVec2(12, 12) : localePoint;
        io.MouseDown[0] = localeTest == 1 || localeTest == 6;
    } else {
        localeTest = -1;
    }
    if (switchChinese || restoreChinese) {
        menu = true;
        panel = false;
        hint = {};
        menuOffset = {};
        const int step = switchChinese ? chineseMenuTest + 1 : 0;
        chineseMenuTest = step;
        io.MousePos = check == 49 ? localePoint
                    : step < 3 ? ImVec2(12, 12)
                    : step < 9 ? localePoint : chineseMenuPoint;
        io.MouseDown[0] = step == 1 || step == 5 || step == 10;
    } else {
        chineseMenuTest = -1;
    }
    if (check == 79) {
        ++autoStep;
        io.MousePos = autoStep < 5 || (autoStep >= 9 && autoStep < 13) ? sourcePoint
                    : autoStep < 9 ? autoPoint : manualPoint;
        io.MouseDown[0] = autoStep == 2 || autoStep == 6 || autoStep == 10 || autoStep == 14;
        if (autoStep == 8 && (options & sourceMask) == learning)
            options = (options & ~sourceMask) | automatic;
    } else {
        autoStep = -1;
    }
    if (check == 7 || check == 13) {
        if (testDestination != (check == 13)) {
            testDestination = check == 13;
            scrollTest = -1;
            scrolled = false;
            panel = false;
        }
        ++scrollTest;
        if (scrollTest == 0)
            testSelected = testDestination ? dst : src;
        io.MousePos = scrollPoint;
        io.MouseDown[0] = scrollTest == 2;
        if (scrollTest == 7 && testDestination) {
            testListWheel(cp.hFocusWindow);
        } else if (scrollTest == 7) {
            PostMessageW(cp.hFocusWindow, WM_MOUSEWHEEL, MAKEWPARAM(0, -WHEEL_DELTA), 0);
            MSG queued{};
            // Simulate the client removing a wheel message without dispatching it.
            PeekMessageW(&queued, cp.hFocusWindow, WM_MOUSEWHEEL, WM_MOUSEWHEEL, PM_REMOVE);
        }
    }
    if (check == 14 || check == 15) {
        io.MousePos = ImVec2(55, 60);
        io.MouseDown[0] = false;
    }
    if (check == 36) {
        menu = true;
        panel = false;
        ++moveTest;
        io.MousePos = moveTest == 0 ? ImVec2(12, 12) : movePoint;
        const int step = std::clamp(moveTest - 2, 0, 5);
        io.MousePos.x += 10 * step;
        io.MousePos.y += 7 * step;
        io.MouseDown[0] = moveTest == 0 || (moveTest >= 2 && moveTest <= 7);
    } else {
        moveTest = -1;
    }
    const bool screenTip = check >= 33 && check <= 35;
    const bool unavailableTip = check == 51 || check == 52;
    const bool checkTip = (check >= 18 && check <= 35) || unavailableTip;
    const int tipCase = (check - 18) % 5;
    if (checkTip) {
        menu = true;
        panel = false;
        enabled = unavailableTip || screenTip || tipCase != 3;
        locale = unavailableTip ? (check == 51 ? englishLocale : 0) : screenTip ? check - 33 : (check - 18) / 5;
        hint = {};
        tipProbe.item = unavailableTip ? check - 47 : screenTip ? 3 : tipCase == 3 ? 0 : tipCase == 4 ? 2 : tipCase;
        tipProbe.shown = nullptr;
        // Dismiss the previous language list outside the settings panel.
        io.MousePos = tipProbe.step < 2 ? ImVec2(12, 12) : tipProbe.point;
        io.MouseDown[0] = tipProbe.step++ == 0;
    } else {
        tipProbe = {};
    }
    if (checkResume) {
        const int pass = resumeProbe.pass++;
        io.MousePos = check == 53 || pass < 2 || pass > 15 ? ImVec2(2, 2)
                    : pass < 7 ? resumeProbe.power : pass < 12 ? resumeProbe.bubble : resumeProbe.label;
        io.MouseDown[0] = check == 54 && (pass == 3 || pass == 8 || pass == 13);
    }
    static int onlineTest = 0;
    static int copyTest = 0;
    copyTest = check == 41 ? copyTest + 1 : 0;
    static int pasteReads=0;
    static bool pasteVerified=false,undoVerified=false;
    static const char *(*previousClipboard)(void*)=nullptr;
    if(check==40 && onlineTest==0){
        pasteReads=0;pasteVerified=undoVerified=false;
        previousClipboard=io.GetClipboardTextFn;
        io.GetClipboardTextFn=[](void*)->const char*{++pasteReads;return "fixture-key";};
    }

    if (check >= 37 && check <= 45) {
        io.MousePos = check == 40 && onlineTest >= 2 ? keyPoint : ImVec2(2, 2);
        io.MouseDown[0] = check == 40 && onlineTest == 3;
        if (check == 40 && onlineTest == 6)
            SendMessageW(cp.hFocusWindow, WM_CHAR, 'X', 0);
        if(check==40){
            auto keyEvent=[&](UINT msg,WPARAM key){SendMessageW(cp.hFocusWindow,msg,key,0);};
            switch(onlineTest){
            case 8: case 16: case 24:case 32:keyEvent(WM_KEYDOWN,VK_CONTROL);break;
            case 9: case 17:keyEvent(WM_KEYDOWN,'A');break;
            case 10:case 18:keyEvent(WM_KEYUP,'A');break;
            case 11:keyEvent(WM_KEYDOWN,'V');break;
            case 12:keyEvent(WM_KEYUP,'V');break;
            case 13:case 19:case 27:case 35:keyEvent(WM_KEYUP,VK_CONTROL);break;
            case 21:keyEvent(WM_CHAR,'Z');break;
            case 25:keyEvent(WM_KEYDOWN,'Z');break;
            case 26:keyEvent(WM_KEYUP,'Z');break;
            case 33:keyEvent(WM_KEYDOWN,'Y');break;
            case 34:keyEvent(WM_KEYUP,'Y');break;
            }
        }
    }
    if (copyTest) {
        io.MousePos = copyTest <= 6 ? copyPoint : copyTest <= 13 ? addPoint : ImVec2(2, 2);
        io.MouseDown[0] = copyTest == 4 || copyTest == 11;
        if (copyTest == 8 && creatingConnection && !hubPanel && !strcmp(form.model, "model-a"))
            strcpy_s(form.model, "model-b");
    }
    pathPreview = check == 46 ? pathPreview + 1 : 0;
    if (pathPreview) {
        io.MousePos = pathPreview < 7 ? gearPoint : pathPreview < 13 ? servicePoint
                    : pathPreview < 18 ? backupPoint : ImVec2(2, 2);
        io.MouseDown[0] = pathPreview == 4 || pathPreview == 9 || pathPreview == 15;
    }
    listWheel = takeListWheel();
    if (checkBook) {
        // Exercise the first group's fold button and all three independent row actions.
        const float width = std::min(530.f,io.DisplaySize.x-16);
        const float height = std::min(book::state.listHeight,io.DisplaySize.y-20);
        const bool click = check == 62 || check == 64 || check == 67 || check == 69 || check == 70 || check == 73;
        io.MousePos = ImVec2(2,2);
        if (bookPass >= 2 && bookPass <= 4 && click)
            io.MousePos = {(io.DisplaySize.x-width)*.5f+(check==70 ? width-33 : check==73 ? width-78 :
                           check==62 ? width-68 : check==67 ? width-40 : 56),
                           (io.DisplaySize.y-height)*.5f+(check==70 ? 29 : check==64 || check==73 ? 132 : 168)};
        io.MouseDown[0] = bookPass == 3 && click;
    }
    if (checkCache) {
        // Case 74 enters through the incoming section. Case 75 stops at confirmation.
        const bool point = cachePass >= 2 && cachePass <= 4;
        const ImVec2 target = check == 74 ? diskCache::linkCenter : check==76 ? ImVec2(io.DisplaySize.x*.5f,io.DisplaySize.y*.5f-87) :
                              check==77 ? ImVec2(io.DisplaySize.x*.5f+216,174) :
                              check==78 ? ImVec2(2,2) :
                              ImVec2(io.DisplaySize.x*.5f+104,io.DisplaySize.y*.5f+137);
        io.MousePos = point ? target : ImVec2(2,2);
        io.MouseDown[0] = point && cachePass == 3;
    }
    if (menu && (panel || pathOpen || book::state.open || diskCache::browsing()) && listWheel)
        io.AddMouseWheelEvent(0, float(listWheel) / 120.f);
    pathOpen = false;
    // The DX9 renderer has no platform backend to supply frame timing.
    using Clock = std::chrono::steady_clock;
    static auto previousFrame = Clock::now();
    const auto now = Clock::now();
    io.DeltaTime = std::clamp(std::chrono::duration<float>(now - previousFrame).count(), .00001f, .1f);
    previousFrame = now;
    if (check)
        io.DeltaTime = screenTip || unavailableTip || checkResume ? .1f : 1.f / 60.f;
    previewAnimation = check != 0;
    NewFrame();
    if (escapeMenu && menu && book::state.open)
        book::escape();
    if (check == 4 || check == 5 || check == 56) {
        menu = false;
        hit = nullptr;
        auto d = GetBackgroundDrawList();
        d->AddRectFilled({41, 136}, {465, 164}, IM_COL32(0, 0, 0, 170), 2);
        d->AddText({49, 141}, IM_COL32_WHITE,
                   check == 56 ? testedCommandSource.c_str() : "Где можно арендовать машину?");
        hint = {
            check == 56 ? testedCommand : check == 4 ? testedTranslation : "",
            check == 5 ? 1 : 2, 41, 169, 424, GetTickCount64() - 380};
    }
    if (check == 72) {
        menu=false;
        auto background=GetBackgroundDrawList();
        background->AddRectFilled({148,154},{606,189},IM_COL32(23,21,30,255),4);
        background->AddRect({148,154},{606,189},IM_COL32(216,210,226,255),4);
        background->AddText({161,162},IM_COL32_WHITE,"Can I pay by card?");
    }
    if (check == 4 || check == 56 || check == 59 || check == 72) {
        for (auto &word : live.words)
            word.born = GetTickCount64() - 300;
    }
    if (check == 3)
        enabled = false;

    if (pathPreview) {
        menu = enabled = true;
        panel = false;
        menuOffset = {};
        locale = 1;
    }
    if ((check >= 37 && check <= 41 && copyTest <= 1) || check == 57) {
        enabled = menu = panel = true;
        menuOffset = {};
        locale = 1;
        hubPanel = check == 41 || check == 57;
        creatingConnection = false;
        provider = check == 38 ? 16 : check == 39 ? 1 : check == 40 ? 2 : 10;
        if (check != 40 || onlineTest == 0)
            online_form(provider, &form, 0);
        if (check == 40)
            ++onlineTest;
    }
    textLocale = locale == chineseLocale && !menuHanAvailable ? englishLocale : locale;
    if (check == 14 || check == 15) {
        menu = true;
        panel = false;
        hint = {};
        if (check == 15)
            hint = {testedTranslation, 2, 20, 165, 360, GetTickCount64() - 380};
    }
    // Draw the same overlays under settings. Only the settings window owns
    // clicks while it is open. Game geometry is in unscaled viewport pixels.
    bool drewDraft = false, drewOriginal = false;
    if (hint.state) {
        draftBar(float(client.right) / io.DisplaySize.x, float(client.bottom) / io.DisplaySize.y, scale);
        drewDraft = true;
        if (menu)
            chat_event(32768);
    } else if (hit && hit->slot < f.entries.size() && !f.entries[hit->slot].original.empty() &&
               (!menu || !IsWindowHovered(ImGuiHoveredFlags_AnyWindow))) {
        tooltip(f.entries[hit->slot]);
        drewOriginal = true;
        if (menu)
            chat_event(16384);
    }
    if (showRoom && !hint.state) {
        tooltip(roomHover.item);
        drewOriginal = true;
    }
    if (showReply) {
        const char *label = replyStatus == ReplyStatus::InsertFailed
            ? tr("Команда не вставлена. Очистите чат и повторите.", "Command not inserted. Clear the chat field and retry.",
                 "Команду не вставлено. Очистьте поле чату та повторіть.", "未插入命令，请清空聊天输入框后重试。")
            : replyStatus == ReplyStatus::Translating
            ? tr("Перевожу ответ…", "Translating reply…", "Перекладаю відповідь…", "正在翻译回复…")
            : replyStatus == ReplyStatus::Sent
            ? tr("Ответ отправлен", "Reply sent", "Відповідь надіслано", "回复已发送")
            : replyStatus == ReplyStatus::Cancelled
            ? tr("Отправка ответа отменена", "Reply cancelled", "Надсилання відповіді скасовано", "回复已取消")
            : tr("Ответ не отправлен. Повторите ввод.", "Reply failed. Enter it again.", "Відповідь не надіслано. Введіть ще раз.", "回复发送失败，请重新输入。");
        float wrap = io.DisplaySize.x - 48.f;
        auto size = CalcTextSize(label, nullptr, false, wrap);
        float left = (io.DisplaySize.x - size.x) * .5f;
        auto draw = GetForegroundDrawList();
        draw->AddRectFilled({left - 12, 16}, {left + size.x + 12, 32 + size.y}, IM_COL32(29, 22, 43, 242), 7);
        draw->AddText(GetFont(), GetFontSize(), {left, 24}, IM_COL32(239, 230, 255, 255), label, nullptr, wrap);
    }
    if (unavailableTip) {
        Frame sample = f;
        sample.flags &= ~((4u | 8u) << 16);
        const unsigned saved = options;
        options &= ~(4u | 8u);
        settings(sample);
        options = saved;
    } else if (check == 6 || check == 11 || check == 80 || check == 81) {
        panel = false;
        Frame sample = f;
        sample.status = check == 6 ? 68 : 0;
        enabled = true;
        menu = true;
        const auto saved = options;
        const int savedSrc = src, savedLocale = textLocale, savedMenu = locale;
        if (check == 11 || check == 81) options |= automatic;
        if (check == 80) options |= learning;
        if (check == 81) {
            src = 12;
            locale = textLocale = 0;
        }
        settings(sample);
        src = savedSrc;
        locale = savedMenu;
        textLocale = savedLocale;
        choice = route();
        options = saved;
    } else if (menu && diskCache::page.open)
        diskCache::draw(demo);
    else if (menu && book::state.open)
        book::draw();
    else if (menu)
        settings(f);
    Render();
    auto draws = GetDrawData();
    if (scale < 1.f) {
        draws->ScaleClipRects({scale, scale});
        for (auto list : draws->CmdLists)
            for (auto &vertex : list->VtxBuffer) {
                vertex.pos.x *= scale;
                vertex.pos.y *= scale;
            }
        draws->DisplaySize = {float(vp.Width), float(vp.Height)};
    }
    // Observe the actual device callback before depending on it. Some
    // wrappers present on a different device or thread.
    const bool present = (!demo || previewPresent) && !previewTarget && watchUiPresent(d)
        && (previewPresent || (d == presentDevice && lastPresent >= retryPresent && GetTickCount64() - lastPresent < 1000));
    if (draws->TotalVtxCount && present) {
        pendingOverlay = {draws, nullptr, drewOriginal, true, true};
    } else if (draws->TotalVtxCount) {
        const bool late = lateSupported(d);
        // After a missed screen callback, draw directly on every visible frame
        // until that callback resumes. Never draw the fallback into a cache.
        const bool direct = (!late || missedScene) && onOutput(d, previewTarget);
        if (late)
            pendingOverlay = {direct ? nullptr : draws, previewTarget, drewOriginal, true};
        if (direct) {
            ImGui_ImplDX9_RenderDrawData(draws);
            ui_overlay_event(3);
        }
    }
    if (!demo && menu && book::state.open && !book::state.requested.empty()) {
        std::string command;
        command.swap(book::state.requested);
        book::insert(command);
        if (!menu) book::close();
    }
    if (check == 54 && resumeProbe.pass == 22)
        menu = false;
    settingsVisible.store(menu);
    updateWheel(menu);
    if (checkCache) return (check<76 || diskCache::page.browse) &&
        (check!=77 || diskCache::page.confirm!=0) && diskCache::page.open && diskCache::page.sample[4] == 918 &&
        diskCache::page.pending == (check == 75 ? diskCache::ClearAll : diskCache::Query);
    if (checkBook) {
        const auto &s = book::state;
        if (check == 68) return !s.open && dictionary_count(f.profile) == 8;
        if (check == 69) return s.requested == "/pay" && s.deleting.empty() && !s.editing;
        if (check == 70) return GetCurrentContext()->OpenPopupStack.Size == 1;
        if (check == 71) return s.reset == book::Reset::Clear && dictionary_count(f.profile) == 8;
        if (check == 73) {
            for (auto p = book::renameLabel(); *p;) {
                unsigned code;
                p += ImTextCharFromUtf8(&code,p,nullptr);
                if (!heading->FindGlyphNoFallback(ImWchar(code))) return false;
            }
            return s.editing && !s.renaming.empty() && s.renaming == s.category &&
                s.requested.empty() && s.collapsed.empty() && s.deleting.empty();
        }
        if (!s.requested.empty()) return false;
        if (check == 64) return s.collapsed.size() == 1;
        if (check == 67) return s.deleting == "/pay" && !s.editing;
        if (check == 65) return s.rows.size() == 2;
        if (check == 66) return s.rows.empty();
        if (check == 62) return s.editing && !s.bulk && s.deleting.empty() && !strcmp(s.name,"/llenar");
        if (check == 63) return s.bulk && !s.editing && s.rows.size() == 8;
        return s.groups.size() == 4;
    }
    if (checkResume)
        return check == 53 ? !enabled && !(options & 12) && resumeProbe.power.x > 0
                           : enabled && (options & 15) == 15 && choice == f.mode;
    if (pathPreview)
        return pathOpen && pathPreview >= 17;
    if (checkTip) {
        if (!tipProbe.shown || !*tipProbe.shown)
            return false;
        for (auto list : draws->CmdLists)
            if (list->_OwnerName && !strncmp(list->_OwnerName, "##Tooltip_", 10) &&
                list->VtxBuffer.Size > 4)
                return true;
        return false;
    }
    if(check==40){
        if(onlineTest==15)pasteVerified=pasteReads==1&&!strcmp(form.key,"fixture-key");
        if(onlineTest==30)undoVerified=!form.key[0];
        bool passed=pasteVerified && undoVerified && !strcmp(form.key,"Z");
        if(onlineTest>=39)io.GetClipboardTextFn=previousClipboard;
        return passed;
    }
    if (check == 36)
        return moveTest >= 4 && menuOffset.x - moveStart.x > 20 && menuOffset.y - moveStart.y > 10;
    if (check == 14)
        return menu && drewOriginal;
    if (check == 15)
        return menu && drewDraft && IsRectEmpty(&editButton);
    if (check == 16)
        return localeOpened;
    if (switchChinese || restoreChinese) {
        const bool compact = io.Fonts->TexWidth * io.Fonts->TexHeight <= 1024 * 512;
        const bool readable = check != 49
            ? menuHanAvailable && textLocale == chineseLocale && coversMenuHan(*io.Fonts->Fonts[0])
            : !menuHanAvailable && textLocale == englishLocale && strstr(localeHelp(), "Windows");
        return locale == chineseLocale && compact && io.Fonts->TexID && readable;
    }
    if (check == 79)
        return src == 0 && (options & sourceMask) == (autoStep < 8 || autoStep >= 15 ? 0u : automatic);
    if (check == 11)
        return menuMeasured.y < 460 && GetIO().Fonts->Fonts[0]->FindGlyphNoFallback(0x10c) &&
               GetIO().Fonts->Fonts[0]->FindGlyphNoFallback(0x160);
    if (check == 13) {
        const auto hebrew = visualLine("שלום 42", sizeof("שלום 42") - 1);
        const auto arabic = visualLine("سلام 123", sizeof("سلام 123") - 1);
        if ((!hebrew.empty() && hebrew != "42 םולש") ||
            (!arabic.empty() && arabic != "123 \ufee1\ufefc\ufeb3"))
            return false;
    }
    if (check == 7 || check == 13)
        return scrolled && testLanguageSelection(check == 13);
    return check == 4 ? testRevisions() : menu;
}

bool previewLateFrame(){return lateFrame;}
