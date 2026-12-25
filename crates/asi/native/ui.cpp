#include "input.h"
#include <cmath>
#include "imgui.h"
#include "imgui_impl_dx9.h"

namespace {

Snapshot latest;
unsigned revision = 0;
int scrollTest = -1;
int listWheel = 0;
ImVec2 scrollPoint{};
bool scrolled = false;
ImGuiContext *ctx = nullptr;
IDirect3DDevice9 *device = nullptr;
bool menu = false, enabled = false;
int choice = 0, codec = 0, src = 0, dst = 1, locale = 0;
unsigned options = 47;

auto accent = ImVec4(.80f, .70f, 1.f, 1);
auto muted = ImVec4(.76f, .72f, .83f, 1);
const char *tr(const char *ru, const char *en, const char *uk) {
    return locale == 1 ? en : locale == 2 ? uk : ru;
}
#include "routes.h"
const char *languages[][14] = {
    {"Английский", "Русский", "Украинский", "Белорусский", "Итальянский", "Болгарский", "Испанский",
     "Немецкий", "Польский", "Сербский", "Французский", "Румынский", "Португальский", "Корейский"},
    {"English", "Russian", "Ukrainian", "Belarusian", "Italian", "Bulgarian", "Spanish", "German", "Polish",
     "Serbian", "French", "Romanian", "Portuguese", "Korean"},
    {"Англійська", "Російська", "Українська", "Білоруська", "Італійська", "Болгарська", "Іспанська",
     "Німецька", "Польська", "Сербська", "Французька", "Румунська", "Португальська", "Корейська"}};
const char *pages[] = {"Windows-1251", "Windows-1252", "Windows-949", "UTF-8", "Windows-1250"};
const char *locales[] = {"RU", "EN", "UA"};
int route() {
    for (int i = 1; i < IM_ARRAYSIZE(routes); ++i)
        if (routes[i].src == src && routes[i].dst == dst)
            return i;
    return 0;
}
ImFont *heading = nullptr;
void fonts(ImGuiIO &io) {
    char path[MAX_PATH] = {};
    GetWindowsDirectoryA(path, MAX_PATH);
    auto dir = std::string(path) + "\\Fonts\\";
    static const ImWchar latin[] = {0x20, 0x24f, 0x400, 0x52f, 0x2000, 0x206f, 0x2190, 0x2193, 0};
    static const ImWchar hangul[] = {0x1100, 0x11ff, 0x3130, 0x318f, 0xac00, 0xd7a3, 0};
    ImFontConfig cfg;
    cfg.OversampleH = 3;
    cfg.OversampleV = 2;
    cfg.RasterizerMultiply = 1.13f;
    auto file = dir + "seguisb.ttf";
    if (GetFileAttributesA(file.c_str()) == INVALID_FILE_ATTRIBUTES)
        file = dir + "arialbd.ttf";
    if (!io.Fonts->AddFontFromFileTTF(file.c_str(), 17.5f, &cfg, latin))
        io.Fonts->AddFontDefault();
    auto titleFile = file;
    file = dir + "malgun.ttf";
    if (GetFileAttributesA(file.c_str()) != INVALID_FILE_ATTRIBUTES) {
        cfg.MergeMode = true;
        cfg.OversampleH = 1;
        cfg.OversampleV = 1;
        io.Fonts->AddFontFromFileTTF(file.c_str(), 16, &cfg, hangul);
    }
    cfg.MergeMode = false;
    cfg.OversampleH = 3;
    cfg.OversampleV = 2;
    heading = io.Fonts->AddFontFromFileTTF(titleFile.c_str(), 21, &cfg, latin);
    if (!heading)
        heading = io.Fonts->Fonts[0];
}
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
    float dt = std::min(250u, unsigned(now) - last) * .001f;
    v += ((active ? 1.f : 0.f) - v) * (1 - std::exp(-dt * 21));
    store->SetInt(id ^ 0xd68c15df, int(now));
    store->SetFloat(id, v);
    return v;
}
void toggleRow(const char *label, unsigned mask, float width) {
    using namespace ImGui;
    bool power = mask == 16;
    PushID(int(mask));
    auto pos = GetCursorScreenPos();
    if (InvisibleButton("switch", {width, 24}))
        options ^= mask;
    bool on = (options & mask) != 0;
    float t = ease(GetID("on"), on), hover = ease(GetID("hover"), IsItemHovered());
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
bool pick(const char *id, int &index, const char **items, int count, float width) {
    using namespace ImGui;
    auto p = GetCursorScreenPos();
    SetNextItemWidth(width);
    if (count > 7)
        SetNextWindowSizeConstraints({width + 30, 0}, {width + 30, 7 * GetTextLineHeightWithSpacing() +
                                                                       2 * GetStyle().WindowPadding.y -
                                                                       GetStyle().ItemSpacing.y});
    bool open = BeginCombo(id, items[index], ImGuiComboFlags_NoArrowButton);
    bool changed = false;
    if (open) {
        if (count > 7 && listWheel && !IsWindowAppearing()) {
            float step = GetTextLineHeightWithSpacing() * 3.f;
            SetScrollY(
                std::clamp(GetScrollY() - step * float(listWheel) / WHEEL_DELTA, 0.f, GetScrollMaxY()));
        }
        if (scrollTest >= 0 && count > 7) {
            scrollPoint = {GetWindowPos().x + 28, GetWindowPos().y + 38};
            if (GetScrollY() > 0)
                scrolled = true;
        }
        for (int i = 0; i < count; ++i) {
            auto pos = GetCursorScreenPos();
            bool selected = i == index;
            if (selected)
                PushStyleColor(ImGuiCol_Text, accent);
            if (Selectable(items[i], selected)) {
                index = i;
                changed = true;
            }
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
        EndCombo();
    }
    float x = p.x + width - 15, y = p.y + GetFrameHeight() * .5f;
    auto d = GetWindowDrawList();
    d->AddLine({x - 4, y - 2}, {x, y + 2}, GetColorU32(accent), 1.6f);
    d->AddLine({x, y + 2}, {x + 4, y - 2}, GetColorU32(accent), 1.6f);
    return changed;
}
#include "models.inl"
void settings(const Frame &f, bool demo) {
    using namespace ImGui;
    const int oldSrc = src, oldDst = dst, oldCodec = codec, oldLocale = locale;
    const unsigned oldOptions = options;
    const bool oldEnabled = enabled;
    auto size = GetIO().DisplaySize;
    if (panel && compactPanel()) {
        modelPanel();
        return;
    }
    SetNextWindowPos({size.x * .5f - (panel ? (sideWidth() + sideGap) * .5f : 0), size.y * .5f},
                     ImGuiCond_Always, {.5f, .5f});
    const bool tight = size.y < 450 || (enabled && f.status != 0 && size.y < 512);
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
    float phase = ease(GetID("headerGlow"), enabled);
    for (int i = 0; i < 7; i++) {
        float k = float(i);
        d->AddBezierCubic({x + w * .31f, bottom}, {x + w * .51f, bottom - 5 - k * 3},
                          {x + w * .49f, top + 9 + k * 6 - phase * 6}, {x + w * .70f, top},
                          IM_COL32(181, 131, 255, 14 + 2 * i), 1, 24);
    }
    d->AddLine({x - pad, bottom}, {x + w + pad, bottom}, IM_COL32(161, 116, 227, 75));
    float mid = y + h * .5f;
    d->AddRectFilled({x, mid - 13}, {x + 24, mid + 5}, lilac, 6);
    d->AddTriangleFilled({x + 4, mid + 3}, {x + 4, mid + 10}, {x + 12, mid + 3}, lilac);
    d->AddRectFilled({x + 11, mid - 5}, {x + 32, mid + 12}, IM_COL32(111, 65, 215, 255), 5);
    for (int i = 0; i < 3; i++)
        d->AddCircleFilled({x + 17 + 4.5f * i, mid + 3.5f}, 1.3f, IM_COL32_WHITE);
    d->AddText(heading, heading->FontSize, {x + 42, mid - heading->FontSize * .5f}, IM_COL32_WHITE,
               "SAMP Translator");
    float badge = x + 50 + heading->CalcTextSizeA(heading->FontSize, FLT_MAX, 0, "SAMP Translator").x;
    if (badge + 32 < x + w - 134) {
        d->AddRectFilled({badge, mid - 10}, {badge + 33, mid + 10}, IM_COL32(126, 83, 205, 85), 6);
        d->AddText({badge + 7, mid - 9}, GetColorU32(accent), "2.0");
    }
    Dummy({w - 140, h});
    SameLine();
    SetCursorPosY(mid - GetWindowPos().y - 12);
    if (enabled)
        options |= 16;
    else
        options &= ~16u;
    toggleRow("##power", 16, 32);
    if (IsItemHovered())
        SetTooltip("%s", enabled ? tr("Выключить перевод", "Turn off translation", "Вимкнути переклад")
                                 : tr("Включить перевод", "Enable translation", "Увімкнути переклад"));
    enabled = (options & 16) != 0;
    options &= ~16u;
    SameLine();
    SetCursorPosY(p.y - GetWindowPos().y);
    pick("##locale", locale, locales, 3, 58);
    if (IsItemHovered())
        SetTooltip("%s", tr("Язык меню", "Menu language", "Мова меню"));
    SameLine();
    if (InvisibleButton("##close", {26, h}))
        menu = false;
    auto c = IsItemHovered() ? IM_COL32_WHITE : GetColorU32(muted);
    for (float k : {-5.f, 5.f})
        d->AddLine({x + w - 18, mid - k}, {x + w - 8, mid + k}, c, 1.7f);
    SetCursorPosY(bottom - GetWindowPos().y + (tight ? 8 : 14));
    float half = (w - 48) * .5f;
    TextColored(muted, "%s", tr("Язык сервера", "Server language", "Мова сервера"));
    SameLine(pad + half + 48);
    TextColored(muted, "%s", tr("Ваш язык", "Your language", "Ваша мова"));
    if (scrollTest >= 0 && scrollTest < 4)
        scrollPoint = {GetCursorScreenPos().x + 30, GetCursorScreenPos().y + 12};
    if (pick("##src", src, languages[locale], 14, half)) {
        if (src == dst)
            dst = src == 0 ? 1 : 0;
        enabled = true;
    }
    SameLine();
    auto a = GetCursorScreenPos();
    if (InvisibleButton("##swap", {32, h})) {
        std::swap(src, dst);
        enabled = true;
    }
    float glow = ease(GetID("swapGlow"), IsItemHovered());
    d->AddCircleFilled({a.x + 16, a.y + h * .5f}, h * .5f, IM_COL32(147, 92, 241, int(35 + 70 * glow)));
    if (IsItemHovered())
        SetTooltip("%s", tr("Поменять языки местами", "Swap languages", "Поміняти мови місцями"));
    auto col = IsItemHovered() ? IM_COL32_WHITE : lilac;
    for (float k : {1.f, -1.f}) {
        float r = a.x + 16 + (7 + glow * 2) * k, t = a.y + h * .5f - 4 * k;
        d->AddLine({r - 14 * k, t}, {r, t}, col, 1.7f);
        d->AddLine({r - 4 * k, t - 4 * k}, {r, t}, col, 1.7f);
    }
    SameLine();
    if (pick("##dst", dst, languages[locale], 14, half)) {
        if (src == dst)
            src = dst == 0 ? 1 : 0;
        enabled = true;
    }
    if (!demo) {
        AlignTextToFramePadding();
        TextColored(muted, "%s", tr("Кодировка сервера", "Server encoding", "Кодування сервера"));
        SameLine(pad + half + 48);
        pick("##codec", codec, pages, 5, half);
        if (std::any_of(f.samples.begin(), f.samples.end(), [](auto &v) { return !v.empty(); })) {
            const auto &line = f.samples[codec];
            auto pos = GetCursorScreenPos();
            auto label = line.empty() ? tr("Попробуйте другую кодировку", "Try a different encoding",
                                           "Спробуйте інше кодування")
                                      : line.c_str();
            const char *end = label + strlen(label);
            const bool cut = CalcTextSize(label).x > w;
            if (cut) {
                const float allowed = w - CalcTextSize("…").x - 2;
                while (end > label && CalcTextSize(label, end).x > allowed) {
                    --end;
                    while (end > label && (*end & 0xc0) == 0x80)
                        --end;
                }
            }
            std::string shown(label, end);
            if (cut)
                shown += "…";
            d->AddText(pos, GetColorU32(muted), shown.c_str());
            Dummy({w, GetTextLineHeight()});
            if (cut && IsItemHovered()) {
                BeginTooltip();
                PushTextWrapPos(340);
                TextUnformatted(label);
                PopTextWrapPos();
                EndTooltip();
            }
        }
    }
    {
        AlignTextToFramePadding();
        TextColored(muted, "%s", tr("Режим перевода", "Translation mode", "Режим перекладу"));
        SameLine(pad + half + 48);
        char label[96];
        if (modelData[0] == 2 && modelData[2])
            snprintf(label, sizeof label, "%s %.0f%%", profileLabel(), 100. * modelData[1] / modelData[2]);
        else
            snprintf(label, sizeof label, "%s", profileLabel());
        auto bp = GetCursorScreenPos();
        PushStyleVar(ImGuiStyleVar_ButtonTextAlign, {0.f, .5f});
        if (Button(label, {half, GetFrameHeight()}))
            panel = !panel;
        PopStyleVar();
        float bx = bp.x + half - 15, by = bp.y + GetFrameHeight() * .5f;
        for (float k : {-4.f, 4.f})
            d->AddLine({bx - 2, by + k}, {bx + 2, by}, GetColorU32(accent), 1.7f);
        if (IsItemHovered())
            SetTooltip("%s", tr("Выбрать модель перевода", "Choose a model", "Вибрати модель"));
    }
    const char *codes[] = {"EN", "RU", "UK", "BE", "IT", "BG", "ES",
                           "DE", "PL", "SR", "FR", "RO", "PT", "KO"};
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
        auto path = std::string(codes[outgoing ? dst : src]) + "  →  " + codes[outgoing ? src : dst];
        float right = at.x + w - CalcTextSize(path.c_str()).x;
        d->AddText({right, at.y + 2}, GetColorU32(muted), path.c_str());
        d->AddLine({at.x + 34 + CalcTextSize(title).x, ay}, {right - 12, ay},
                   GetColorU32(ImGuiCol_Separator));
        Dummy({w, 21});
    };
    auto feature = [&](const char *label, unsigned bit, float width, const char *help) {
        BeginDisabled(!(f.flags >> 16 & bit));
        toggleRow(label, bit, width);
        if (IsItemHovered(ImGuiHoveredFlags_DelayNormal)) {
            BeginTooltip();
            PushTextWrapPos(300);
            TextUnformatted(help);
            PopTextWrapPos();
            EndTooltip();
        }
        EndDisabled();
    };
    section(tr("Входящие сообщения", "Incoming translation", "Переклад із сервера"), false);
    feature(tr("Сообщения в чате", "Chat messages", "Повідомлення в чаті"), 1, cell,
            tr("Переводить сообщения игроков и сервера.", "Translate player and server messages.",
               "Перекладати повідомлення гравців і сервера."));
    SameLine(pad + cell + gap);
    feature(tr("Текст диалогов", "Dialog text", "Текст діалогів"), 2, cell,
            tr("Переводить текст, который сервер показывает в диалоговых окнах.",
               "Translate text in server dialogs.", "Перекладати текст у вікнах сервера."));
    feature(tr("Реплики над игроками", "Chat bubbles", "Репліки над гравцями"), 4, cell,
            tr("Переводить фразы, которые появляются над головой игрока.", "Translate speech above players.",
               "Перекладати репліки над головою гравця."));
    SameLine(pad + cell + gap);
    feature(tr("3D-надписи", "3D labels", "3D-написи"), 8, cell,
            tr("Переводить надписи у зданий, машин и других объектов.",
               "Translate labels near buildings and vehicles.", "Перекладати написи біля будівель і машин."));
    feature(tr("Показывать оригинал при наведении", "Show original when hovering over chat",
               "Оригінал при наведенні на рядок чату"),
            32, w,
            tr("Наведите курсор на перевод в чате, чтобы прочитать исходное сообщение.",
               "Hover over translated chat text to see the original.",
               "Наведіть курсор на переклад у чаті, щоб побачити оригінал."));
    section(tr("Перевод при отправке", "Outgoing translation", "Переклад перед надсиланням"), true);
    feature(tr("Сообщения в чат", "My chat messages", "Надсилання в чат"), 256, cell,
            tr("Enter — отправить перевод\nAlt+Enter — отправить без перевода",
               "Enter — send translation\nAlt+Enter — send original",
               "Enter — надіслати переклад\nAlt+Enter — надіслати оригінал"));
    SameLine(pad + cell + gap);
    feature(tr("Ответы в диалоги", "Dialog replies", "Відповіді в діалогах"), 512, cell,
            tr("Переводить введённый ответ на язык сервера. Пароли не переводятся.",
               "Translate text you type in server dialogs. Password fields are skipped.",
               "Перекладати текст, який ви вводите у вікнах сервера. Поля паролів пропускаються."));
    choice = route();
    if (oldSrc != src || oldDst != dst || oldEnabled != enabled || oldLocale != locale || oldCodec != codec ||
        oldOptions != options) {
        apply_settings(codec, choice, (enabled ? 0 : 16) | (options & 815) | (unsigned(locale) << 6));
    }
    if (enabled && choice == f.mode && f.status != 0) {
        Separator();
        if (f.status < 0) {
            TextColored(muted, "%s",
                        tr("Не удалось загрузить модель", "Download failed", "Помилка завантаження"));
            SameLine();
            if (Button(tr("Повторить", "Retry", "Повторити")))
                apply_settings(codec, choice, (options & 815) | (unsigned(locale) << 6));
        } else {
            bool reverse = f.status > 128;
            int progress = f.status - (reverse ? 128 : 0) - 2;
            auto label = reverse ? tr("Перевод на язык сервера", "Reply model", "Модель для відповідей")
                                 : tr("Перевод на ваш язык", "Language model", "Мовна модель");
            TextColored(muted, "%s", label);
            if (progress >= 0) {
                SameLine(GetWindowWidth() - 54);
                TextColored(accent, "%d%%", progress);
                ProgressBar(progress / 100.f, {-1, 5}, "");
            } else {
                SameLine();
                TextColored(accent, "%s", tr("Подготовка…", "Preparing…", "Підготовка…"));
            }
        }
    }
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
void draftBar(float scaleX, float scaleY) {
    using namespace ImGui;
    auto screen = GetIO().DisplaySize;
    float width = std::min(screen.x - 12, std::clamp(float(hint.width), 230.f, 560.f));
    auto msg =
        hint.state == -2
            ? tr("Ответ слишком длинный для этого диалога", "Reply does not fit", "Відповідь не вміщується")
        : hint.state < 0 ? tr("Не удалось перевести", "Translation unavailable", "Не вдалося перекласти")
        : hint.state == 3 && hint.text.empty() ? tr("Продолжение", "Next part", "Продовження")
                                               : hint.text.c_str();
    bool animated = (hint.state == 1 || hint.state == 2) && !hint.text.empty();
    if (!animated)
        live = {};
    float lineHeight = animated && live.update(hint.text, GetTickCount64()) ? live.layout(width - 60) : 0;
    float body =
        std::max(32.f, (lineHeight ? lineHeight : CalcTextSize(msg, nullptr, false, width - 60).y) + 15);
    const char *keys = tr("Enter — отправить перевод     Alt+Enter — без перевода",
                          "Enter  —  translation     Alt+Enter  —  original",
                          "Enter  —  переклад     Alt+Enter  —  без перекладу");
    if (hint.state < 0)
        keys = tr("Alt+Enter  —  без перевода", "Alt+Enter  —  original", "Alt+Enter  —  без перекладу");
    if (hint.state == 3)
        keys = tr("Enter — отправить исправленный текст", "Enter — send edited text",
                  "Enter — надіслати виправлений текст");
    bool showKeys = !hint.dialog;
    float height = body + (showKeys ? CalcTextSize(keys, nullptr, false, width - 24).y + 5 : 0);
    float x = std::clamp(float(hint.x), 6.f, screen.x - width - 6);
    float y = std::clamp(float(hint.y), 6.f, std::max(6.f, screen.y - height - 6));
    SetNextWindowPos({x, y});
    SetNextWindowSize({width, height});
    PushStyleVar(ImGuiStyleVar_WindowPadding, {0, 0});
    Begin("##draft", nullptr,
          ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoSavedSettings | ImGuiWindowFlags_NoMove |
              ImGuiWindowFlags_NoFocusOnAppearing | ImGuiWindowFlags_NoNav);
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
            live.layout(width - 60, d, {x + 21, y + 7});
        else
            d->AddText(GetFont(), GetFontSize(), {x + 21, y + 7 + 2 * (1 - t)},
                       IM_COL32(243, 239, 255, int(170 + 85 * t)), msg, nullptr, width - 60);
        if (hint.state == 2) {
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
                                   "Перенести переклад у поле введення"));
                TextColored(muted, "%s",
                            tr("Отредактируйте текст и нажмите Enter.", "Edit the text and press Enter.",
                               "Відредагуйте текст і натисніть Enter."));
                if (!hint.dialog)
                    TextColored(muted, "%s",
                                tr("Alt+Enter — отправить без перевода.",
                                   "Alt+Enter sends the text as typed.",
                                   "Alt+Enter надішле текст без перекладу."));
                EndTooltip();
            }
        }
    }
    End();
    PopStyleVar();
}
void tooltip(const Hit &hit, const Frame &f) {
    using namespace ImGui;
    auto &item = f.entries[hit.slot];
    const char *text = item.original.c_str();
    if (item.original.empty())
        return;
    const auto screen = GetIO().DisplaySize;
    const float limit = std::min(380.f, screen.x - 56);
    auto sz = CalcTextSize(text, nullptr, false, limit);
    const float width = std::max(124.f, sz.x + 30);
    float y = hit.rect.bottom + 6;
    if (y + sz.y + 60 > screen.y)
        y = std::max(4.f, hit.rect.top - sz.y - 64);
    float x = std::clamp(float(hit.rect.left), 4.f, std::max(4.f, screen.x - width - 5));
    if (hit.rect.right + width + 20 < screen.x) {
        x = hit.rect.right + 12.f;
        y = std::clamp(hit.rect.top - 8.f, 4.f, std::max(4.f, screen.y - sz.y - 64));
    }
    SetNextWindowPos({x, y});
    SetNextWindowSize({width, 0});
    PushStyleVar(ImGuiStyleVar_WindowPadding, {10, 7});
    PushStyleVar(ImGuiStyleVar_ItemSpacing, {4, 4});
    Begin("##original", nullptr,
          ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoInputs | ImGuiWindowFlags_NoFocusOnAppearing |
              ImGuiWindowFlags_AlwaysAutoResize | ImGuiWindowFlags_NoSavedSettings);
    TextColored(accent, "%s", tr("Оригинал", "Original", "Оригінал"));
    auto origin = GetCursorScreenPos();
    auto list = GetWindowDrawList();
    float dx = 0, dy = 0;
    for (const auto &[rgb, span] : item.source) {
        auto tint = IM_COL32((rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255, 255);
        const char *ptr = span.data(), *end = ptr + span.size();
        while (ptr < end) {
            const char *next = ptr + 1;
            while (next < end && (*next & 0xc0) == 0x80)
                ++next;
            float advance = GetFont()->CalcTextSizeA(GetFontSize(), FLT_MAX, 0, ptr, next).x;
            if (dx + advance > width - 20) {
                dx = 0;
                dy += GetTextLineHeight();
            }
            list->AddText({origin.x + dx + 1, origin.y + dy + 1}, IM_COL32_BLACK, ptr, next);
            list->AddText({origin.x + dx, origin.y + dy}, tint, ptr, next);
            dx += advance;
            ptr = next;
        }
    }
    Dummy({width - 20, dy + GetTextLineHeight()});
    End();
    PopStyleVar(2);
}
} // namespace

// Build a temporary draw argument only for strings the stock font can reproduce.
// The client retains its original history, opacity, F7 and resolution-dependent outline.
static std::string clientString(const Item &item) {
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
extern "C" void st_publish(int page, int mode, int status, unsigned flags, const Message *data,
                           unsigned count, const char *const *samples) {
    auto f = std::make_shared<Frame>();
    for (int i = 0; i < 5; ++i)
        f->samples[i] = samples[i];
    f->flags = flags;
    f->page = page;
    f->mode = mode;
    f->status = status;
    f->version = ++revision;
    for (unsigned i = 0; i < count; i++) {
        auto &m = data[i];
        if (m.slot >= 100)
            continue;
        auto &e = f->entries[m.slot];
        e.raw.assign(m.raw, m.len);
        e.original = m.original;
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
        if (e.original != e.display)
            e.native = clientString(e);
    }
    std::atomic_store(&latest, Snapshot(std::move(f)));
}
Snapshot current() { return std::atomic_load(&latest); }
void lostUi() {
    if (ctx && device) {
        ImGui::SetCurrentContext(ctx);
        ImGui_ImplDX9_InvalidateDeviceObjects();
    }
}
bool renderUi(IDirect3DDevice9 *d, const Frame &f, const Hit *hit, bool toggle, bool demo, int check) {
    using namespace ImGui;
    if (toggle) {
        panel = false;
        menu = !menu;
        choice = (demo && !check && !f.mode) ? 1 : f.mode;
        codec = f.page;

        options = f.flags & 815;
        locale = std::min(2u, (f.flags >> 6) & 3);
        enabled = choice != 0 && !(f.flags & 16);
        src = routes[choice].src;
        dst = routes[choice].dst;
    }
    if (!menu)
        locale = std::min(2u, (f.flags >> 6) & 3);
    settingsVisible.store(menu);
    updateWheel(menu);
    if (!hint.state)
        live = {};
    editButton = {};
    if (!demo && !hit && !menu && !hint.state)
        return false;
    D3DVIEWPORT9 vp{};
    D3DDEVICE_CREATION_PARAMETERS cp{};
    if (!d || FAILED(d->GetViewport(&vp)) || FAILED(d->GetCreationParameters(&cp)) || vp.Width < 340 ||
        vp.Height < 270) {
        menu = false;
        return false;
    }
    if (!ctx) {
        ctx = CreateContext();
        auto &io = GetIO();
        io.IniFilename = nullptr;
        io.LogFilename = nullptr;
        fonts(io);
        style();
    }
    SetCurrentContext(ctx);
    if (d != device) {
        if (device)
            ImGui_ImplDX9_Shutdown();
        if (!ImGui_ImplDX9_Init(d)) {
            device = nullptr;
            menu = false;
            return false;
        }
        device = d;
    }
    auto &io = GetIO();
    // A very small viewport scales the entire settings canvas and its hit targets together.
    const float scale = menu ? std::min({1.f, vp.Width / 464.f, vp.Height / 440.f}) : 1.f;
    io.DisplaySize = {vp.Width / scale, vp.Height / scale};
    POINT p{};
    GetCursorPos(&p);
    ScreenToClient(cp.hFocusWindow, &p);
    RECT client{};
    GetClientRect(cp.hFocusWindow, &client);
    io.MousePos = {float(p.x) * io.DisplaySize.x / std::max(1L, client.right),
                   float(p.y) * io.DisplaySize.y / std::max(1L, client.bottom)};
    // A fullscreen device can lose its hardware cursor without losing SA-MP's input mode.
    // Keep the pointer in the same DX9 pass and coordinate space as the widgets.
    CURSORINFO ci{sizeof(CURSORINFO)};
    io.MouseDrawCursor = menu && !demo && GetForegroundWindow() == cp.hFocusWindow &&
                         (!GetCursorInfo(&ci) || !(ci.flags & CURSOR_SHOWING));
    io.MouseDown[0] = (menu || hint.state == 2) && GetForegroundWindow() == cp.hFocusWindow &&
                      (GetAsyncKeyState(VK_LBUTTON) & 0x8000);
    if (check == 7) {
        ++scrollTest;
        io.MousePos = scrollPoint;
        io.MouseDown[0] = scrollTest == 2;
        if (scrollTest == 7) {
            PostMessageW(cp.hFocusWindow, WM_MOUSEWHEEL, MAKEWPARAM(0, -WHEEL_DELTA), 0);
            MSG queued{};
            // Simulate the client removing a wheel message without dispatching it.
            PeekMessageW(&queued, cp.hFocusWindow, WM_MOUSEWHEEL, WM_MOUSEWHEEL, PM_REMOVE);
        }
    }
    listWheel = scrollDelta.exchange(0);
    ImGui_ImplDX9_NewFrame();
    NewFrame();
    Hit hovered{};
    if (demo) {
        auto list = GetBackgroundDrawList();
        int y = 26;
        for (unsigned i = 0; i < 100; i++) {
            auto &e = f.entries[i];
            if (e.raw.empty())
                continue;
            const char *text = e.display.c_str();
            auto w = CalcTextSize(text).x;
            if (!check)
                list->AddText({27.f, float(y + 1)}, IM_COL32_BLACK, text);
            if (!check)
                list->AddText({26.f, float(y)}, IM_COL32_WHITE, text);
            if ((f.flags & 32) && (io.MousePos.y >= y && io.MousePos.y < y + 22 && io.MousePos.x >= 26 &&
                                   io.MousePos.x < 26 + w) ||
                (check == 1 && i == 1)) {
                hovered = {{26, y, check ? 370L : LONG(26 + w), y + 22}, i};
                hit = &hovered;
            }
            y += 23;
        }
    }
    if (check == 4 || check == 5) {
        menu = false;
        hit = nullptr;
        auto d = GetBackgroundDrawList();
        d->AddRectFilled({41, 136}, {465, 164}, IM_COL32(0, 0, 0, 170), 2);
        d->AddText({49, 141}, IM_COL32_WHITE, "Где можно арендовать машину?");
        hint = {
            check == 4 ? testedTranslation : "", check == 4 ? 2 : 1, 41, 169, 424, GetTickCount64() - 380};
    }
    if (check == 4) {
        for (auto &word : live.words)
            word.born = GetTickCount64() - 300;
    }
    if (check == 3)
        enabled = false;
    model_info(modelData);
    if (check >= 8) {
        enabled = menu = panel = true;
        modelData[0] = check == 8 ? 0 : check == 9 ? 2 : 4;
        modelData[1] = 1230000000;
        modelData[2] = 3553000000u;
        modelData[3] = 211;
        modelData[4] = 103;
        modelData[5] = 3553000000u;
    }
    if (check == 6) {
        Frame sample = f;
        sample.status = 68;
        sample.samples[3] =
            "Добро пожаловать на сервер! Для начала игры откройте меню и выберите нужный раздел.";
        enabled = true;
        menu = true;
        settings(sample, false);
    } else if (menu)
        settings(f, demo && !check);
    else {
        if (hint.state)
            draftBar(float(client.right) / vp.Width, float(client.bottom) / vp.Height);
        else if (hit)
            tooltip(*hit, f);
    }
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
    ImGui_ImplDX9_RenderDrawData(draws);
    settingsVisible.store(menu);
    updateWheel(menu);
    return check == 4 ? testRevisions() : check == 7 ? scrolled : menu;
}
