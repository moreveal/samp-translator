struct OnlineForm {
    unsigned incoming, outgoing, backup, tokens, format, completion;
    char url[512], key[1024], model[256];
};
extern "C" bool online_form(unsigned, OnlineForm *, unsigned);
extern "C" void online_stats(unsigned, unsigned *);
unsigned provider = 2;
OnlineForm form{};
ImVec2 keyPoint{}, copyPoint{}, addPoint{};
unsigned net[9]{};
extern "C" unsigned online_kind(unsigned);
const char *providerName(unsigned i) {
    if (i >= 17)
        i = online_kind(i);
    static const char *names[] = {"Local",
                                  "Yandex Cloud",
                                  "OpenAI",
                                  "DeepSeek",
                                  "OpenRouter",
                                  "Gemini",
                                  "Groq",
                                  "Qwen",
                                  "Ollama",
                                  "LM Studio",
                                  "OpenAI Compatible",
                                  "DeepL Free",
                                  "DeepL Pro",
                                  "Google Translate",
                                  "LibreTranslate",
                                  "Firefox CPU",
                                  "YandexFree"};
    return names[i];
}
const char *netStatus(unsigned i) {
    switch (i) {
    case 1:
        return tr("Сервер отвечает", "Server reachable", "Сервер відповідає", "服务器可达");
    case 2:
        return tr("Перевод работает", "Translation OK", "Переклад працює", "翻译正常");
    case 3:
        return tr("Нужен ключ", "Key required", "Потрібен ключ", "需要 API 密钥");
    case 4:
        return tr("Проверьте ключ", "Check key", "Перевірте ключ", "请检查密钥");
    case 5:
        return tr("Регион недоступен", "Region blocked", "Регіон недоступний", "区域不可用");
    case 6:
        return tr("Доступ запрещён", "Access denied", "Доступ заборонено", "访问被拒绝");
    case 7:
        return tr("Квота исчерпана", "Quota exhausted", "Квоту вичерпано", "额度已用完");
    case 8:
        return tr("Проверьте модель", "Check model", "Перевірте модель", "请检查模型");
    case 9:
        return tr("Слишком часто", "Rate limited", "Забагато запитів", "请求过于频繁");
    case 10:
        return tr("Проверьте настройки", "Check settings", "Перевірте параметри", "请检查设置");
    case 11:
        return tr("Сбой сервиса", "Service error", "Збій сервісу", "服务错误");
    case 12:
        return tr("Некорректный ответ", "Invalid response", "Хибна відповідь", "响应无效");
    case 13:
        return tr("Нет соединения", "Connection failed", "Немає зв’язку", "连接失败");
    case 14:
        return tr("Проверка…", "Checking…", "Перевірка…", "检查中…");
    default:
        return tr("Не проверен", "Unchecked", "Не перевірено", "未检查");
    }
}
extern "C" size_t online_models(unsigned, char *, size_t, unsigned *);
bool hubPanel = true;
struct Hub {
    unsigned incoming, outgoing, path[9], backup[9];
    unsigned defaultFor(unsigned index) const {
        return index == 6 || index == 7 ? outgoing : incoming;
    }
};
struct HubEntry {
    unsigned slot, kind;
    char name[384];
};
extern "C" bool online_hub(Hub *, bool);
extern "C" size_t online_entries(HubEntry *, size_t);
extern "C" unsigned online_add(unsigned, OnlineForm *);
extern "C" void online_remove(unsigned);
bool creatingConnection = false;
bool saveFailed = false;
void openConnection(unsigned slot, bool create) {
    provider = slot;
    creatingConnection = create;
    saveFailed = false;
    online_form(provider, &form, 0);
    hubPanel = false;
}
Hub hub{};
HubEntry entries[49]{};
size_t entryCount = 0;
bool languageModel(unsigned kind) { return kind >= 2 && kind <= 10; }
bool customServer(unsigned kind) { return kind == 7 || kind == 10 || kind == 14; }
float onlineHeight() {
    if (hubPanel)
        return entryCount ? 364.f : 340.f;
    unsigned kind = online_kind(provider);
    int fields = int(customServer(kind)) + int(kind != 16) + int(kind <= 10);
    return 246.f + fields * 64.f + (languageModel(kind) ? 106.f : kind == 16 ? 34.f : 0.f);
}
const char *connectionName(unsigned slot) {
    static char labels[49][640];
    if (!slot)
        return tr("На компьютере", "On this PC", "На комп’ютері", "在本机");
    for (size_t i = 0; i < entryCount; ++i)
        if (entries[i].slot == slot) {
            snprintf(labels[slot], sizeof labels[slot], "%s%s%s", providerName(slot),
                     entries[i].name[0] ? " / " : "", entries[i].name);
            return labels[slot];
        }
    return providerName(slot);
}
void chevron(ImVec2 p, bool right = false) {
    auto d = ImGui::GetWindowDrawList();
    for (float a : {-4.f, 4.f})
        d->AddLine(right ? ImVec2(p.x - 2, p.y + a) : ImVec2(p.x + a, p.y - 2),
                   right ? ImVec2(p.x + 2, p.y) : ImVec2(p.x, p.y + 2), ImGui::GetColorU32(accent), 1.6f);
}
int pathPreview = 0;
ImVec2 gearPoint{}, servicePoint{}, backupPoint{};
bool pathOpen = false;
void centeredIcon(ImDrawList *draw, ImVec2 center, ImWchar code, ImU32 color) {
    auto font = ImGui::GetFont();
    const ImWchar icon = font->FindGlyphNoFallback(code) ? code : 0x2026;
    const auto glyph = font->FindGlyph(icon);
    // Center visible glyph bounds instead of the font baseline.
    const float scale = ImGui::GetFontSize() / font->FontSize;
    const float x = std::round(center.x - (glyph->X0 + glyph->X1) * scale * .5f);
    const float y = std::round(center.y - (glyph->Y0 + glyph->Y1) * scale * .5f);
    font->RenderChar(draw, ImGui::GetFontSize(), {x, y}, color, icon);
}
void pathSettings(const char *title, unsigned index) {
    using namespace ImGui;
    PushID(int(index));
    const auto pos = GetCursorScreenPos();
    if (pathPreview && index == 0)
        gearPoint = {pos.x + 12, pos.y + 12};
    if (InvisibleButton("##pathSettings", {24, 24}))
        OpenPopup("##translatorChoice");
    const bool hover = IsItemHovered();
    auto draw = GetWindowDrawList();
    centeredIcon(draw, {pos.x + 12, pos.y + 12}, 0xe713,
                 hover ? IM_COL32_WHITE : IM_COL32(164, 151, 185, 255));
    if (!IsPopupOpen("##translatorChoice")) {
        if (hover) {
            entryCount = online_entries(entries, 49);
            auto route = hub.path[index] == ~0u ? hub.defaultFor(index) : hub.path[index];
            SetTooltip("%s · %s", tr("Переводчик", "Translator", "Перекладач", "翻译器"), connectionName(route));
        }
        PopID();
        return;
    }
    PushStyleVar(ImGuiStyleVar_WindowPadding, {13, 12});
    PushStyleVar(ImGuiStyleVar_PopupRounding, 10);
    PushStyleVar(ImGuiStyleVar_ItemSpacing, {8, 8});
    const auto viewport = GetIO().DisplaySize;
    float left = pos.x + 326 < viewport.x ? pos.x + 30 : pos.x - 300;
    if (left < 4)
        left = (viewport.x - 294) * .5f;
    SetNextWindowPos({left, std::max(5.f, std::min(pos.y - 12, viewport.y - 284))});
    SetNextWindowSize({294, 0});
    if (BeginPopup("##translatorChoice", ImGuiWindowFlags_AlwaysAutoResize)) {
        pathOpen = true;
        entryCount = online_entries(entries, 49);
        auto &value = hub.path[index];
        auto &backup = hub.backup[index];
        const unsigned prev = value, oldBackup = backup;
        const unsigned inherited = hub.defaultFor(index);
        TextColored(accent, "%s", title);
        const float width = GetContentRegionAvail().x;
        constexpr float row = 32, gap = 3;
        const float visible = float(std::min<size_t>(entryCount + 2, 5));
        BeginChild("##translators", {width, visible * (row + gap) - gap}, false, ImGuiWindowFlags_NoBackground);
        PushStyleVar(ImGuiStyleVar_ItemSpacing, {0, gap});
        char inheritedName[768];
        snprintf(inheritedName, sizeof inheritedName, "%s · %s",
                 tr("По умолчанию", "Default", "Типово", "默认"), connectionName(inherited));
        for (size_t i = 0; i < entryCount + 2; ++i) {
            const unsigned slot = i == 0 ? ~0u : i == 1 ? 0 : entries[i - 2].slot;
            const char *text = i == 0 ? inheritedName : connectionName(slot);
            PushID(int(slot));
            if (InvisibleButton("##option", {GetContentRegionAvail().x, row}))
                value = slot;
            const auto p = GetItemRectMin(), end = GetItemRectMax();
            const float center = (p.y + end.y) * .5f;
            if (pathPreview && slot == 16)
                servicePoint = {p.x + 30, center};
            auto list = GetWindowDrawList();
            const bool chosen = value == slot;
            if (chosen || IsItemHovered())
                list->AddRectFilled(p, end,
                    chosen ? IM_COL32(70, 47, 107, 255) : IM_COL32(49, 39, 68, 255), 7);
            list->PushClipRect(p, {end.x - 30, end.y}, true);
            list->AddText({p.x + 10, std::floor(center - GetTextLineHeight() * .5f)}, IM_COL32_WHITE, text);
            list->PopClipRect();
            if (chosen)
                selectionMark(list, {end.x - 17, center});
            if (IsItemHovered() && CalcTextSize(text).x > end.x - p.x - 40)
                SetTooltip("%s", text);
            PopID();
        }
        PopStyleVar();
        EndChild();
        if (!entryCount || (value == ~0u ? inherited : value) != 0) {
            auto line = GetCursorScreenPos();
            GetWindowDrawList()->AddLine(line, {line.x + width, line.y}, GetColorU32(ImGuiCol_Separator));
            Dummy({width, 1});
        }
        if ((value == ~0u ? inherited : value) != 0) {
            if (pathPreview) {
                auto p = GetCursorScreenPos();
                backupPoint = {p.x + width - 16, p.y + 12};
            }
            SetCursorPosX(GetCursorPosX() + 10);
            toggleRow(tr("Локальный резерв", "Local fallback", "Локальний резерв", "本地备用"), 128, width - 11, &backup);
            if (IsItemHovered())
                SetTooltip("%s", tr("При сбое сервиса переводит компьютер", "Use this PC if the service fails",
                                    "Якщо сервіс недоступний, перекладає комп’ютер", "服务失败时使用本机翻译"));
        }
        if (!entryCount && Button(tr("+ Добавить сервис", "+ Add service", "+ Додати сервіс", "+ 添加服务"), {width, 30})) {
            panel = true;
            openConnection(16, true);
            CloseCurrentPopup();
        }
        if (prev != value || oldBackup != backup)
            online_hub(&hub, true);
        EndPopup();
    }
    PopStyleVar(3);
    PopID();
}
void onlineSettings(float w) {
    using namespace ImGui;
    auto d = GetWindowDrawList();
    auto origin = GetWindowPos();
    float offsetY = 0;
    auto pt = [&](float x, float y) { return ImVec2(origin.x + 15 + x, origin.y + y + offsetY); };
    auto at = [&](float x, float y) { SetCursorPos({15 + x, y + offsetY}); };
    auto soft = GetColorU32(muted);
    constexpr auto violet = IM_COL32(194, 164, 255, 255);
    auto label = [&](float y, const char *s) { d->AddText(pt(0, y), soft, s); };
    auto button = [&](float x, float y, float width, float height, const char *text, bool primary = false) {
        at(x, y);
        bool clicked = InvisibleButton(text, {width, height});
        bool hover = IsItemHovered();
        auto fill = primary ? (hover ? IM_COL32(141, 88, 242, 255) : IM_COL32(119, 68, 216, 255))
                            : (hover ? IM_COL32(65, 47, 97, 255) : IM_COL32(46, 36, 67, 255));
        d->AddRectFilled(pt(x, y), pt(x + width, y + height),
                         IsItemActive() ? IM_COL32(92, 54, 166, 255) : fill, 7);
        d->AddRect(pt(x, y), pt(x + width, y + height), IM_COL32(191, 157, 255, hover ? 140 : 55), 7);
        auto size = CalcTextSize(text);
        d->AddText(pt(x + (width - size.x) * .5f, y + (height - size.y) * .5f),
                   primary || hover ? IM_COL32_WHITE : IM_COL32(222, 206, 255, 255), text);
        return clicked;
    };
    auto compactButton = [&](float y, const char *text) {
        float width = CalcTextSize(text).x + 22;
        return button(w - width, y - 4, width, 25, text);
    };
    PushStyleVar(ImGuiStyleVar_FramePadding, {12, 7});
    PushStyleVar(ImGuiStyleVar_ItemSpacing, {8, 8});
    entryCount = online_entries(entries, 49);
    online_stats(provider, net);
    auto chooseProvider = [&](float y, unsigned current) {
        at(0, y);
        SetNextItemWidth(w);
        if (BeginCombo("##provider", providerName(provider), ImGuiComboFlags_NoArrowButton | ImGuiComboFlags_HeightRegular)) {
            if (IsWindowAppearing() && (net[7] || net[8]))
                for (unsigned j = 1; j <= 16; ++j)
                    if (j != 15)
                        online_form(j, &form, 4);
            for (unsigned i = 1; i <= 16; ++i) {
                if (i == 15)
                    continue;
                unsigned stat[9]{};
                online_stats(i, stat);
                auto p = GetCursorScreenPos();
                if (Selectable(providerName(i), i == current) && i != current) {
                    openConnection(i, true);
                }
                if (i == 16 && IsItemHovered())
                    SetTooltip("%s", tr("Из версии 1.9, без API-ключа", "From version 1.9, no API key",
                                        "З версії 1.9, без API-ключа", "1.9 版本起，无需 API 密钥"));
                if (stat[0]) {
                    auto list = GetWindowDrawList();
                    bool ok = stat[0] <= 2;
                    auto col = ok              ? IM_COL32(144, 221, 173, 255)
                               : stat[0] == 14 ? soft
                                               : IM_COL32(245, 174, 113, 255);
                    list->AddCircleFilled({p.x + w - 49, p.y + 9}, 3.5f, col);
                    if (ok) {
                        char ms[32];
                        snprintf(ms, sizeof ms, "%u ms", stat[1] ? stat[1] : stat[2]);
                        list->AddText({p.x + w - 56 - CalcTextSize(ms).x, p.y}, soft, ms);
                    }
                    if (IsItemHovered())
                        SetTooltip("%s", netStatus(stat[0]));
                }
            }
            if (Selectable(tr("Проверить все", "Check all", "Перевірити всі", "全部检查")))
                for (unsigned j = 1; j <= 16; ++j)
                    if (j != 15)
                        online_form(j, &form, 2);

            EndCombo();
        }
        chevron(pt(w - 15, y + 15));
    };
    if (hubPanel) {
        online_hub(&hub, false);
        Hub before = hub;
        d->AddRectFilled(pt(0, 47), pt(w, 111), IM_COL32(35, 29, 50, 255), 10);
        cpuIcon(d, pt(24, 79));
        d->AddText(pt(45, 59), IM_COL32_WHITE, "Firefox Translations · CPU");
        d->AddText(pt(45, 80), soft,
                   tr("Машинный перевод без истории чата", "Offline machine translation without chat history",
                      "Машинний переклад без історії чату", "离线机器翻译，不使用聊天记录"));
        at(0, 119);
        PushTextWrapPos(15 + w);
        TextColored(muted, "%s",
                    tr("Для перевода с контекстом подключи языковую модель через API или запусти свою в Ollama либо LM Studio.",
                       "For chat context, connect a language model via API or run your own with Ollama or LM Studio.",
                       "Для перекладу з контекстом підключи мовну модель через API або запусти свою в Ollama чи LM Studio.",
                       "想结合聊天上下文翻译，建议通过 API 接入大语言模型，或用 Ollama、LM Studio 在本机运行模型。"));
        PopTextWrapPos();
        offsetY = -8;
        label(178, tr("Онлайн-сервисы", "Online services", "Онлайн-сервіси", "在线服务"));
        auto add = tr("+ Добавить", "+ Add", "+ Додати", "+ 添加");
        bool adding = entryCount ? compactButton(178, add)
                                 : button(0, 205, w, 36, tr("+ Добавить сервис", "+ Add service", "+ Додати сервіс", "+ 添加服务"));
        if (adding)
            openConnection(16, true);
        if (!entryCount) {
            at(0, 250);
            PushTextWrapPos(15 + w);
            TextColored(muted, "%s", tr("Выберите сервис для каждого пункта через шестерёнку.",
                                        "Use the gear beside each switch to choose a service for that item.",
                                        "Виберіть сервіс для кожного пункту за допомогою шестерні.", "点击每个开关旁的齿轮，为对应项目选择服务。"));
            PopTextWrapPos();
        } else {
            at(0, 202);
            BeginChild("##subscriptions", {w, 83}, false, ImGuiWindowFlags_NoBackground);
            PushStyleVar(ImGuiStyleVar_ItemSpacing, {0, 4});
            const float rowWidth = GetContentRegionAvail().x;
            constexpr float rowHeight = 36, actionWidth = 34, inset = 4;
            for (size_t i = 0; i < entryCount; ++i) {
                unsigned slot = entries[i].slot;
                PushID(int(slot));
                auto pos = GetCursorScreenPos();
                const bool canCopy = languageModel(entries[i].kind);
                const float editWidth = rowWidth - inset - actionWidth * (canCopy ? 2 : 1);
                if (InvisibleButton("##entry", {editWidth, rowHeight}))
                    openConnection(slot, false);
                bool hovered = IsItemHovered();
                auto list = GetWindowDrawList();
                list->AddRectFilled(pos, {pos.x + rowWidth, pos.y + rowHeight},
                                    hovered ? IM_COL32(49, 33, 78, 255) : IM_COL32(35, 29, 50, 255), 8);
                const char *name = connectionName(slot);
                list->PushClipRect(pos, {pos.x + editWidth - 4, pos.y + rowHeight}, true);
                list->AddText({pos.x + 10, pos.y + std::floor((rowHeight - GetFontSize()) * .5f)}, IM_COL32_WHITE, name);
                list->PopClipRect();
                if (hovered && CalcTextSize(name).x > editWidth - 14)
                    SetTooltip("%s", name);
                auto action = [&](const char *id, ImVec2 &center) {
                    SameLine(0, 0);
                    bool clicked = InvisibleButton(id, {actionWidth, rowHeight});
                    const auto start = GetItemRectMin();
                    center = {start.x + actionWidth * .5f, start.y + rowHeight * .5f};
                    if (IsItemHovered())
                        list->AddRectFilled({center.x - 14, center.y - 14}, {center.x + 14, center.y + 14},
                                            IM_COL32(65, 47, 97, 255), 6);
                    return clicked;
                };
                if (canCopy) {
                    if (action("##duplicate", copyPoint))
                        openConnection(slot, true);
                    const auto ink = IsItemHovered() ? IM_COL32_WHITE : violet;
                    const float x = copyPoint.x, y = copyPoint.y;
                    list->AddRect({x - 7, y - 7}, {x + 3, y + 3}, ink, 2, 0, 1.5f);
                    list->AddRectFilled({x - 4, y - 4}, {x + 7, y + 7},
                                        IsItemHovered() ? IM_COL32(65, 47, 97, 255) : IM_COL32(35, 29, 50, 255), 2);
                    list->AddRect({x - 3, y - 3}, {x + 7, y + 7}, ink, 2, 0, 1.5f);
                    if (IsItemHovered())
                        SetTooltip("%s", tr("Создать копию для другой модели", "Duplicate for another model",
                                            "Створити копію для іншої моделі", "复制连接以使用其他模型"));
                }
                ImVec2 removePoint;
                if (action("##remove", removePoint))
                    online_remove(slot);
                for (float k : {-5.f, 5.f})
                    list->AddLine({removePoint.x + k, removePoint.y - 5}, {removePoint.x - k, removePoint.y + 5},
                                  IsItemHovered() ? IM_COL32_WHITE : soft, 1.5f);
                if (IsItemHovered())
                    SetTooltip("%s", tr("Удалить подключение", "Remove connection", "Видалити підключення", "删除连接"));
                PopID();
            }
            PopStyleVar();
            EndChild();
        }
        if (!entryCount)
            offsetY -= 24;
        const float col = (w - 16) * .5f;
        auto select = [&](float x, const char *id, unsigned &value) {
            at(x, 324);
            SetNextItemWidth(col);
            if (BeginCombo(id, connectionName(value), ImGuiComboFlags_NoArrowButton | ImGuiComboFlags_HeightRegular)) {
                if (Selectable(connectionName(0), value == 0))
                    value = 0;
                for (size_t j = 0; j < entryCount; ++j) {
                    PushID(int(entries[j].slot));
                    if (Selectable(connectionName(entries[j].slot), value == entries[j].slot))
                        value = entries[j].slot;
                    PopID();
                }
                EndCombo();
            }
            chevron(pt(x + col - 15, 339));
        };
        label(302, tr("Входящие · по умолчанию", "Incoming · default", "Вхідні · типово", "接收 · 默认"));
        d->AddText(pt(col + 16, 302), soft,
                   tr("Исходящие · по умолчанию", "Outgoing · default", "Вихідні · типово", "发送 · 默认"));
        select(0, "##incoming", hub.incoming);
        select(col + 16, "##outgoing", hub.outgoing);
        if (memcmp(&before, &hub, sizeof hub))
            online_hub(&hub, true);
    } else {
        const unsigned kind = online_kind(provider);
        label(48, tr("Сервис", "Service", "Сервіс", "服务"));
        const char *status = saveFailed || net[6] ? tr("Не сохранено", "Not saved", "Не збережено", "未保存") : netStatus(net[0]);
        float sx = w - 34 - CalcTextSize(status).x;
        auto color = net[0] == 1 || net[0] == 2 ? IM_COL32(148, 224, 175, 255)
                     : net[0] && net[0] != 14   ? IM_COL32(251, 175, 117, 255)
                                                : soft;
        d->AddCircleFilled(pt(sx - 9, 57), 3.5f, color);
        d->AddText(pt(sx, 48), color, status);
        at(sx - 14, 44);
        InvisibleButton("##latency", {CalcTextSize(status).x + 16, 24});
        if (IsItemHovered())
            SetTooltip("%s: %u ms\n%s: %u ms\n%u s  ·  %u tokens%s", tr("Сеть", "Network", "Мережа", "网络"), net[1],
                       tr("Перевод", "Translation", "Переклад", "翻译"), net[2], net[4], net[3],
                       net[5] ? "  ·  fallback" : "");
        at(w - 26, 44);
        if (InvisibleButton("##ping", {26, 26}))
            online_form(provider, &form, 8);
        centeredIcon(d, pt(w - 13, 57), 0xe72c, IsItemHovered() ? IM_COL32_WHITE : violet);
        if (IsItemHovered())
            SetTooltip("%s", tr("Проверить связь без ключа и перевода", "Ping without a key or translation",
                                "Перевірити зв’язок без ключа та перекладу", "无需密钥或翻译即可检测连接"));
        chooseProvider(76, kind);
        if (kind != online_kind(provider)) {
            PopStyleVar(2);
            return;
        }
        float y = 112;
        auto field = [&](const char *id, const char *title, const char *hint, char *buf, size_t len,
                         bool secret = false, bool models = false) {
            label(y, title);
            at(0, y + 22);
            bool clearable = secret && buf[0];
            if (clearable)
                d->AddRectFilled(pt(0, y + 22), pt(w, y + 22 + GetFrameHeight()), GetColorU32(ImGuiCol_FrameBg), 7);
            SetNextItemWidth(models ? w - 36 : clearable ? w - 28 : w);
            bool edited = InputTextWithHint(id, hint, buf, len,
                                            (secret ? ImGuiInputTextFlags_Password : 0));
            if (secret)
                keyPoint = pt(15, y + 35);
            if (clearable) {
                at(w - 28, y + 22);
                if (InvisibleButton("##clearKey", {28, GetFrameHeight()})) {
                    SecureZeroMemory(buf, len);
                    edited = true;
                }
                const float cy = y + 22 + GetFrameHeight() * .5f;
                for (float dx : {-4.f, 4.f})
                    d->AddLine(pt(w - 15 + dx, cy - 4), pt(w - 15 - dx, cy + 4),
                               IsItemHovered() ? IM_COL32_WHITE : soft, 1.6f);
                if (IsItemHovered())
                    SetTooltip("%s", tr("Очистить ключ", "Clear API key", "Очистити ключ", "清除 API 密钥"));
            }
            if (models) {
                d->AddRectFilled(pt(w - 30, y + 22), pt(w, y + 52), GetColorU32(ImGuiCol_FrameBg), 7);
                at(w - 30, y + 22);
                if (InvisibleButton("##chooseModel", {30, 30})) {
                    online_form(provider, &form, 6);
                    OpenPopup("##catalog");
                }
                chevron(pt(w - 15, y + 37));
                SetNextWindowPos(pt(0, y + 54), ImGuiCond_Appearing);
                SetNextWindowSizeConstraints({w, 0}, {w, 190});
                if (BeginPopup("##catalog")) {
                    static char ids[2048][256];
                    unsigned catalog = 0;
                    size_t count = online_models(provider, &ids[0][0], sizeof ids, &catalog);
                    if (!count && catalog >= 3 && catalog != 14)
                        TextDisabled("%s", netStatus(catalog));
                    if (!count)
                        TextWrapped("%s", catalog == 14
                                              ? netStatus(14)
                                              : tr("Введите ID модели вручную", "Type the model ID manually",
                                                   "Введіть ID моделі вручну", "手动输入模型 ID"));
                    ImGuiListClipper clipper;
                    clipper.Begin(int(count));
                    while (clipper.Step())
                        for (int i = clipper.DisplayStart; i < clipper.DisplayEnd; ++i)
                            if (Selectable(ids[i], !strcmp(ids[i], form.model)))
                                strcpy_s(form.model, ids[i]);
                    EndPopup();
                }
            }
            y += 64;
            return edited;
        };
        if (customServer(kind)) {
            if (field("##endpoint", "URL", "https://…", form.url, sizeof form.url))
                SecureZeroMemory(form.key, sizeof form.key);
        }
        if (kind != 16)
            field("##key", tr("Ключ API", "API key", "Ключ API", "API 密钥"),
                  online_kind(provider) >= 8 && online_kind(provider) <= 10 || online_kind(provider) == 14
                      ? tr("Необязательно", "Optional", "Необов’язково", "可选")
                      : "",
                  form.key, sizeof form.key, true);
        if (online_kind(provider) == 1)
            field("##folder", "Folder ID", "", form.model, sizeof form.model);
        else if (online_kind(provider) <= 10)
            field("##model", tr("Модель", "Model", "Модель", "模型"),
                  tr("Выбрать или ввести ID", "Select or type an ID", "Обрати або ввести ID", "选择或输入 ID"), form.model,
                  sizeof form.model, false, true);
        if (kind == 16) {
            label(y + 7, tr("Можно переводить без ключа API.", "No API key needed.",
                            "Можна перекладати без ключа API.", "无需 API 密钥。"));
            y += 34;
        }
        if (languageModel(kind)) {
            label(y, tr("Лимит токенов", "Output token limit", "Ліміт токенів", "输出 token 上限"));
            const char *limits[] = {"32", "64", "128", "256", "512", "1024", "2048", "4096"};
            int index = 0;
            while (index < 7 && (32u << index) < form.tokens)
                ++index;
            at(0, y + 22);
            if (pick("##limit", index, limits, 8, w))
                form.tokens = 32u << index;
            at(0, y + 62);
            toggleRow(tr("Новый параметр лимита OpenAI", "Use the newer OpenAI token limit",
                         "Новий параметр ліміту OpenAI", "使用新版 OpenAI token 上限参数"), 64, w, &form.completion);
            if (IsItemHovered())
                SetTooltip("max_completion_tokens\n%s", tr("Если выключено, используется max_tokens", "Off uses max_tokens",
                                    "Якщо вимкнено, використовується max_tokens", "关闭时使用 max_tokens"));
            y += 106;
        }
        d->AddLine(pt(0, y + 5), pt(w, y + 5), GetColorU32(ImGuiCol_Separator));
        if (button(0, y + 23, 169, 36, tr("Проверить перевод", "Test translation", "Перевірити переклад", "测试翻译")))
            online_form(provider, &form, 7);
        at(182, y + 22);
        PushTextWrapPos(15 + w);
        TextColored(muted, "%s",
                    tr("Отправит тестовый запрос. Сервис может списать плату.",
                       "Sends a test request. The service may charge you for it.",
                       "Надішле тестовий запит. Сервіс може стягнути за нього плату.", "将发送测试请求，服务可能会计费。"));
        PopTextWrapPos();
        bool saved = false;
        for (size_t i = 0; i < entryCount; ++i)
            saved |= entries[i].slot == provider;
        float offset = 0;
        if (saved && !creatingConnection && languageModel(kind)) {
            offset = 181;
            if (button(0, y + 81, offset - 12, 37, tr("Создать копию", "Duplicate", "Створити копію", "创建副本"))) {
                creatingConnection = true;
                saveFailed = false;
            }
        }
        addPoint = pt((w + offset) * .5f, y + 99);
        if (button(offset, y + 81, w - offset, 37,
                   creatingConnection ? tr("Добавить подключение", "Add connection", "Додати підключення", "添加连接")
                                      : tr("Сохранить подключение", "Save connection", "Зберегти підключення", "保存连接"), true)) {
            saveFailed = false;
            bool needsKey = online_kind(provider) < 8 || online_kind(provider) == 11 ||
                            online_kind(provider) == 12 || online_kind(provider) == 13;
            if ((needsKey && !form.key[0]) || !form.url[0] ||
                (online_kind(provider) >= 2 && online_kind(provider) <= 10 && !form.model[0])) {
                online_form(provider, &form, 5);
            } else {

                unsigned slot = creatingConnection ? online_add(provider, &form)
                                                   : (online_form(provider, &form, 1) ? provider : 0);
                if (slot) {
                    provider = slot;
                    online_form(provider, &form, 4);
                    hubPanel = true;
                } else {
                    saveFailed = true;
                }
            }
        }
    }
    PopStyleVar(2);
}
