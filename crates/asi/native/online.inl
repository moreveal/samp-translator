struct OnlineForm {
    unsigned incoming, outgoing, backup, preview, tokens, format, completion;
    char url[512], key[1024], model[256];
};
extern "C" bool online_form(unsigned, OnlineForm *, unsigned);
extern "C" void online_stats(unsigned, unsigned *);
bool onlinePanel = false, routesPanel = false;
unsigned provider = 2;
OnlineForm form{};
ImVec2 keyPoint{};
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
        return tr("Сервер отвечает", "Server reachable", "Сервер відповідає");
    case 2:
        return tr("Перевод работает", "Translation OK", "Переклад працює");
    case 3:
        return tr("Нужен ключ", "Key required", "Потрібен ключ");
    case 4:
        return tr("Проверьте ключ", "Check key", "Перевірте ключ");
    case 5:
        return tr("Регион недоступен", "Region blocked", "Регіон недоступний");
    case 6:
        return tr("Доступ запрещён", "Access denied", "Доступ заборонено");
    case 7:
        return tr("Квота исчерпана", "Quota exhausted", "Квоту вичерпано");
    case 8:
        return tr("Проверьте модель", "Check model", "Перевірте модель");
    case 9:
        return tr("Слишком часто", "Rate limited", "Забагато запитів");
    case 10:
        return tr("Проверьте настройки", "Check settings", "Перевірте параметри");
    case 11:
        return tr("Сбой сервиса", "Service error", "Збій сервісу");
    case 12:
        return tr("Некорректный ответ", "Invalid response", "Хибна відповідь");
    case 13:
        return tr("Нет соединения", "Connection failed", "Немає зв’язку");
    case 14:
        return tr("Проверка…", "Checking…", "Перевірка…");
    default:
        return tr("Не проверен", "Unchecked", "Не перевірено");
    }
}
extern "C" size_t online_models(unsigned, char *, size_t);
extern unsigned modelData[7];
bool advancedPanel = false, hubPanel = true;
struct Hub {
    unsigned incoming, outgoing, local, path[8], backup[8];
};
struct HubEntry {
    unsigned slot, kind;
    char name[384];
};
extern "C" bool online_hub(Hub *, bool);
extern "C" size_t online_entries(HubEntry *, size_t);
extern "C" unsigned online_clone(unsigned);
extern "C" void online_remove(unsigned);
Hub hub{};
HubEntry entries[49]{};
size_t entryCount = 0;
unsigned routeTab = 0;
const char *connectionName(unsigned slot) {
    static char labels[49][640];
    if (!slot)
        return hub.local ? "MADLAD" : "Firefox";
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
void onlineSettings(float w) {
    using namespace ImGui;
    auto d = GetWindowDrawList();
    auto origin = GetWindowPos();
    auto pt = [&](float x, float y) { return ImVec2(origin.x + 15 + x, origin.y + y); };
    auto at = [&](float x, float y) { SetCursorPos({15 + x, y}); };
    auto soft = GetColorU32(muted);
    constexpr auto violet = IM_COL32(194, 164, 255, 255);
    auto label = [&](float y, const char *s) { d->AddText(pt(0, y), soft, s); };
    auto link = [&](float x, float y, const char *s) {
        at(x, y - 3);
        bool clicked = InvisibleButton(s, {CalcTextSize(s).x + 2, 23});
        d->AddText(pt(x, y), IsItemHovered() ? IM_COL32_WHITE : violet, s);
        return clicked;
    };
    auto button = [&](float y, const char *s) {
        at(0, y);
        PushStyleColor(ImGuiCol_Button, ImVec4(.47f, .27f, .85f, 1));
        PushStyleColor(ImGuiCol_ButtonHovered, ImVec4(.55f, .34f, .93f, 1));
        bool clicked = Button(s, {w, 32});
        PopStyleColor(2);
        return clicked;
    };
    PushStyleVar(ImGuiStyleVar_FramePadding, {12, 7});
    PushStyleVar(ImGuiStyleVar_ItemSpacing, {8, 8});
    entryCount = online_entries(entries, 49);
    online_stats(provider, net);
    auto choice = [&](float y, const char *id, unsigned &n, bool config, bool backup = false) {
        at(0, y);
        SetNextItemWidth(w);
        auto name = [&](unsigned i) {
            return i        ? connectionName(i)
                   : backup ? tr("Без резерва", "No fallback", "Без резерву")
                            : connectionName(0);
        };
        if (BeginCombo(id, name(n), ImGuiComboFlags_NoArrowButton | ImGuiComboFlags_HeightRegular)) {
            if (config && IsWindowAppearing() && (net[7] || net[8]))
                for (unsigned j = 1; j <= 16; ++j)
                    if (j != 15)
                        online_form(j, &form, 4);
            for (unsigned j = 0; j < (config ? 17u : unsigned(entryCount) + 1); ++j) {
                unsigned i = config ? j : (j ? entries[j - 1].slot : 0);
                if (config && i == 0)
                    continue;
                if (i == 15 && !backup)
                    continue;
                unsigned stat[9]{};
                if (i && i != 15)
                    online_stats(i, stat);
                auto p = GetCursorScreenPos();
                if (Selectable(name(i), i == n)) {
                    n = i;
                    if (config)
                        online_form(n, &form, 0);
                }
                if (i == 16 && IsItemHovered())
                    SetTooltip("%s", tr("Из версии 1.9, без API-ключа", "From version 1.9, no API key",
                                        "З версії 1.9, без API-ключа"));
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
            if (config && Selectable(tr("Проверить все", "Check all", "Перевірити всі")))
                for (unsigned j = 1; j <= 16; ++j)
                    if (j != 15)
                        online_form(j, &form, 2);

            EndCombo();
        }
        chevron(pt(w - 15, y + 15));
    };
    auto save = [&]() { return online_form(provider, &form, 1); };
    auto nav = [&](float y, const char *text) {
        at(0, y);
        bool go = InvisibleButton(text, {w, 30});
        d->AddText(pt(0, y + 6), IsItemHovered() ? IM_COL32_WHITE : violet, text);
        chevron(pt(w - 14, y + 15), true);
        return go;
    };
    if (hubPanel) {
        online_hub(&hub, false);
        Hub before = hub;
        label(49, tr("Локальная модель", "Local model", "Локальна модель"));
        if(hub.local && modelData[0]){
            char status[96];
            if(modelData[0]==2 && modelData[2])
                snprintf(status,sizeof status,"%.0f%% · %s",100.*modelData[1]/modelData[2],tr("Пауза","Pause","Пауза"));
            else snprintf(status,sizeof status,"%s",modelData[0]==5?tr("Продолжить","Resume","Продовжити"):modelData[0]==4?tr("Готово","Ready","Готово"):modelData[0]>=6?tr("Ошибка","Error","Помилка"):tr("Подготовка…","Preparing…","Підготовка…"));
            if(link(w-CalcTextSize(status).x,49,status) && (modelData[0]==2||modelData[0]==5))
                model_action(modelData[0]==2?2:1);
        }
        const char *local[] = {"Firefox · CPU", "MADLAD · NVIDIA"};
        int selected = int(hub.local);
        at(0, 71);
        if (pick("##local", selected, local, 2, w))
            hub.local = selected;
        label(113, tr("Подключения", "Connections", "Підключення"));
        auto add = tr("+ Добавить", "+ Add", "+ Додати");
        if (link(w - CalcTextSize(add).x, 113, add)) {
            hubPanel = false;
            provider = 16;
            online_form(provider, &form, 0);
        }
        at(0, 138);
        BeginChild("##subscriptions", {w, 83}, false, ImGuiWindowFlags_NoBackground);
        if (!entryCount)
            TextWrapped("%s", tr("Добавь API-подключение. Оно появится в списках ниже.",
                                 "Add an API connection to make it available below.",
                                 "Додай API-підключення, щоб обирати його нижче."));
        for (size_t i = 0; i < entryCount; ++i) {
            unsigned slot = entries[i].slot;
            PushID(int(slot));
            auto pos = GetCursorScreenPos();
            if (InvisibleButton("##entry", {w - 30, 39})) {
                provider = slot;
                online_form(provider, &form, 0);
                hubPanel = false;
            }
            auto list = GetWindowDrawList();
            list->AddRectFilled(pos, {pos.x + w, pos.y + 36},
                                IsItemHovered() ? IM_COL32(49, 33, 78, 255) : IM_COL32(35, 29, 50, 255), 8);
            list->AddText({pos.x + 10, pos.y + 9}, IM_COL32_WHITE, connectionName(slot));
            SetCursorScreenPos({pos.x + w - 26, pos.y + 6});
            if (InvisibleButton("##remove", {24, 24}))
                online_remove(slot);
            for (float k : {-4.f, 4.f})
                list->AddLine({pos.x + w - 17 + k, pos.y + 12}, {pos.x + w - 17 - k, pos.y + 20}, soft, 1.3f);
            PopID();
        }
        EndChild();
        const float col = (w - 16) * .5f;
        auto select = [&](float x, float y, float width, const char *id, unsigned &value, bool inherit, unsigned inherited=0) {
            at(x, y);
            SetNextItemWidth(width);
            char inheritedName[640];
            snprintf(inheritedName,sizeof inheritedName,"%s · %s",connectionName(inherited),tr("от типа","inherited","від типу"));
            const char *name=value==~0u?inheritedName:connectionName(value);
            if (BeginCombo(id, name, ImGuiComboFlags_NoArrowButton | ImGuiComboFlags_HeightRegular)) {
                if (inherit &&
                    Selectable(tr("Наследовать от типа", "Inherit from type", "Успадкувати від типу"),
                               value == ~0u))
                    value = ~0u;
                if (Selectable(connectionName(0), value == 0))
                    value = 0;
                for (size_t j = 0; j < entryCount; ++j)
                    if (Selectable(connectionName(entries[j].slot), value == entries[j].slot))
                        value = entries[j].slot;
                EndCombo();
            }
            chevron(pt(x + width - 15, y + 15));
        };
        label(238, tr("Входящие · по умолчанию", "Incoming · default", "Вхідні · типово"));
        d->AddText(pt(col + 16, 238), soft,
                   tr("Исходящие · по умолчанию", "Outgoing · default", "Вихідні · типово"));
        select(0, 260, col, "##incoming", hub.incoming, false);
        select(col + 16, 260, col, "##outgoing", hub.outgoing, false);
        d->AddLine(pt(0, 308), pt(w, 308), GetColorU32(ImGuiCol_Separator));
        const char *names[] = {tr("Чат", "Chat", "Чат"),
                               tr("Текст диалогов", "Dialog text", "Текст діалогів"),
                               tr("Реплики над игроками", "Chat bubbles", "Репліки над гравцями"),
                               tr("3D-текст", "3D labels", "3D-текст"),
                               "GameText",
                               tr("Интерфейс CEF", "CEF interface", "Інтерфейс CEF"),
                               tr("Мои сообщения", "My messages", "Мої повідомлення"),
                               tr("Ответы в диалоги", "Dialog replies", "Відповіді в діалоги")};
        for (unsigned i = 0; i < 8; ++i) {
            PushID(int(i));
            float x = (i % 2) * (col + 16), y = 324 + (i / 2) * 86;
            d->AddText(pt(x, y), soft, names[i]);
            select(x, y + 21, col, "##route", hub.path[i], true,i<6?hub.incoming:hub.outgoing);
            at(x, y + 55);
            const unsigned effective=hub.path[i]==~0u?(i<6?hub.incoming:hub.outgoing):hub.path[i];
            BeginDisabled(effective==0);
            toggleRow(tr("Локальный резерв", "Local fallback", "Локальний резерв"), 128, col, &hub.backup[i]);
            EndDisabled();
            if (IsItemHovered())
                SetTooltip("%s → %s",
                           hub.path[i] == ~0u ? connectionName(i < 6 ? hub.incoming : hub.outgoing)
                                              : connectionName(hub.path[i]),
                           connectionName(0));
            PopID();
        }
        if (memcmp(&before, &hub, sizeof hub))
            online_hub(&hub, true);
    } else if (routesPanel) {
        const char *paths[] = {tr("Входящие · по умолчанию", "Incoming · default", "Вхідні · типово"),
                               tr("Исходящие · по умолчанию", "Outgoing · default", "Вихідні · типово"),
                               tr("Чат", "Chat", "Чат"),
                               tr("Текст диалогов", "Dialog text", "Текст діалогів"),
                               tr("Реплики над игроками", "Chat bubbles", "Репліки над гравцями"),
                               tr("3D-текст", "3D labels", "3D-текст"),
                               "GameText",
                               tr("Интерфейс CEF", "CEF interface", "Інтерфейс CEF"),
                               tr("Мои сообщения", "My messages", "Мої повідомлення"),
                               tr("Ответы в диалоги", "Dialog replies", "Відповіді в діалоги")};
        int tab = int(routeTab);
        at(0, 50);
        if (pick("##path", tab, paths, 10, w)) {
            routeTab = tab;
            online_hub(&hub, false);
        }
        bool custom = routeTab >= 2;
        unsigned index = custom ? routeTab - 2 : 0;
        unsigned &route = custom ? hub.path[index] : (routeTab ? hub.outgoing : hub.incoming);
        label(102, tr("Предпочтительный переводчик", "Preferred translator", "Бажаний перекладач"));
        if (custom) {
            at(0, 124);
            SetNextItemWidth(w);
            const char *current = route == ~0u
                                      ? tr("Наследовать от типа", "Inherit from type", "Успадкувати від типу")
                                      : connectionName(route);
            if (BeginCombo("##route", current, ImGuiComboFlags_NoArrowButton)) {
                if (Selectable(tr("Наследовать от типа", "Inherit from type", "Успадкувати від типу"),
                               route == ~0u))
                    route = ~0u;
                if (Selectable(connectionName(0), route == 0))
                    route = 0;
                for (size_t i = 0; i < entryCount; ++i)
                    if (Selectable(connectionName(entries[i].slot), route == entries[i].slot))
                        route = entries[i].slot;
                EndCombo();
            }
            chevron(pt(w - 15, 139));
            if (route == ~0u) {
                at(0, 168);
                TextWrapped("%s → %s",
                            index < 6 ? tr("Входящие", "Incoming", "Вхідні")
                                      : tr("Исходящие", "Outgoing", "Вихідні"),
                            connectionName(index < 6 ? hub.incoming : hub.outgoing));
            }
        } else
            choice(124, "##default", route, false);
        unsigned fallback = custom ? hub.backup[index] : 0;
        if (!custom) {
            for (unsigned i = routeTab ? 6 : 0; i < (routeTab ? 8u : 6u); ++i)
                fallback |= hub.backup[i];
        }
        at(0, 216);
        toggleRow(tr("Локальный резерв", "Local fallback", "Локальний резерв"), 128, w, &fallback);
        if (custom)
            hub.backup[index] = fallback;
        else
            for (unsigned i = routeTab ? 6 : 0; i < (routeTab ? 8u : 6u); ++i)
                hub.backup[i] = fallback;
        at(0, 253);
        PushTextWrapPos(15 + w);
        TextColored(muted, "%s",
                    tr("При ошибке API переводит выбранная локальная модель. Без неё остаётся оригинал.",
                       "On API failure, use the selected local model. If unavailable, keep the original.",
                       "При збої API перекладає обрана локальна модель. Якщо її немає, лишається оригінал."));
        PopTextWrapPos();
        if (button(329, tr("Сохранить выбор", "Save selection", "Зберегти вибір"))) {
            if (custom)
                hub.backup[index] = fallback;
            else
                for (unsigned i = routeTab ? 6 : 0; i < (routeTab ? 8u : 6u); ++i)
                    hub.backup[i] = fallback;
            online_hub(&hub, true);
        }
    } else if (advancedPanel) {
        float y = 51;
        if (online_kind(provider) >= 2 && online_kind(provider) <= 10) {
            label(y, tr("Формат ответа", "Response format", "Формат відповіді"));
            const char *formats[] = {"JSON Schema", "JSON Object", "Text"};
            int fmt = int(form.format);
            at(0, y + 22);
            if (pick("##format", fmt, formats, 3, w))
                form.format = fmt;
            y += 70;
            label(y, tr("Лимит токенов", "Output token limit", "Ліміт токенів"));
            const char *limits[] = {"32", "64", "128", "256", "512", "1024", "2048", "4096"};
            int index = 0;
            while (index < 7 && (32u << index) < form.tokens)
                ++index;
            at(0, y + 22);
            if (pick("##limit", index, limits, 8, w))
                form.tokens = 32u << index;
            y += 68;
            at(0, y);
            toggleRow("max_completion_tokens", 64, w, &form.completion);
            if (IsItemHovered())
                SetTooltip("Off: max_tokens");
            y += 39;
        }
        d->AddLine(pt(0, y), pt(w, y), GetColorU32(ImGuiCol_Separator));
        if (nav(y + 8,
                tr("Создать копию с другой моделью", "Copy with another model", "Копія з іншою моделлю"))) {
            unsigned copy = online_clone(provider);
            if (copy) {
                provider = copy;
                online_form(provider, &form, 0);
                advancedPanel = false;
            }
        }
        if (link(0, y + 53,
                 tr("Тест перевода (платно)", "Test translation (billable)", "Тест перекладу (платно)")))
            online_form(provider, &form, 7);
        if (button(329, tr("Сохранить", "Save", "Зберегти")) && save())
            advancedPanel = false;
    } else {
        label(48, tr("Сервис", "Service", "Сервіс"));
        const char *status = net[6] ? tr("Не сохранено", "Not saved", "Не збережено") : netStatus(net[0]);
        float sx = w - 30 - CalcTextSize(status).x;
        auto color = net[0] == 1 || net[0] == 2 ? IM_COL32(148, 224, 175, 255)
                     : net[0] && net[0] != 14   ? IM_COL32(251, 175, 117, 255)
                                                : soft;
        d->AddCircleFilled(pt(sx - 9, 57), 3.5f, color);
        d->AddText(pt(sx, 48), color, status);
        at(sx - 14, 44);
        InvisibleButton("##latency", {w - 13 - sx, 24});
        if (IsItemHovered())
            SetTooltip("%s: %u ms\n%s: %u ms\n%u s  ·  %u tokens%s", tr("Сеть", "Network", "Мережа"), net[1],
                       tr("Перевод", "Translation", "Переклад"), net[2], net[4], net[3],
                       net[5] ? "  ·  fallback" : "");
        at(w - 23, 44);
        if (InvisibleButton("##refresh", {24, 25}))
            online_form(provider, &form, 8);
        if (IsItemHovered())
            SetTooltip("%s", tr("Проверить сеть", "Check network", "Перевірити мережу"));
        d->PathArcTo(pt(w - 11, 57), 6, -1.5708f, 3.92699f, 24);
        d->PathStroke(violet, 0, 1.5f);
        d->AddPolyline(std::array<ImVec2, 3>{pt(w - 11, 47), pt(w - 11, 51), pt(w - 15, 51)}.data(), 3,
                       violet, 0, 1.6f);
        choice(70, "##provider", provider, true);
        float y = 112;
        auto field = [&](const char *id, const char *title, const char *hint, char *buf, size_t len,
                         bool secret = false, bool models = false) {
            label(y, title);
            at(0, y + 22);
            SetNextItemWidth(models ? w - 36 : w);
            bool edited = InputTextWithHint(id, hint, buf, len,
                                            ImGuiInputTextFlags_NoUndoRedo |
                                                (secret ? ImGuiInputTextFlags_Password : 0));
            if (secret)
                keyPoint = pt(15, y + 35);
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
                    static char ids[512][256];
                    size_t count = online_models(provider, &ids[0][0], sizeof ids);
                    if (!count && net[0] >= 3 && net[0] != 14)
                        TextDisabled("%s", netStatus(net[0]));
                    if (!count)
                        TextWrapped("%s", net[0] == 14
                                              ? netStatus(14)
                                              : tr("Введите ID модели вручную", "Type the model ID manually",
                                                   "Введіть ID моделі вручну"));
                    for (size_t i = 0; i < count; ++i)
                        if (Selectable(ids[i]))
                            strcpy_s(form.model, ids[i]);
                    EndPopup();
                }
            }
            y += 64;
            return edited;
        };
        if (online_kind(provider) == 7 || online_kind(provider) == 10 || online_kind(provider) == 14) {
            if (field("##endpoint", "URL", "https://…", form.url, sizeof form.url))
                SecureZeroMemory(form.key, sizeof form.key);
        }
        if (form.key[0]) {
            auto clear = tr("Очистить", "Clear", "Стерти");
            if (link(w - CalcTextSize(clear).x, y, clear)) {
                SecureZeroMemory(form.key, sizeof form.key);
                save();
            }
        }
        if (provider != 16)
            field("##key", tr("Ключ API", "API key", "Ключ API"),
                  online_kind(provider) >= 8 && online_kind(provider) <= 10 || online_kind(provider) == 14
                      ? tr("Необязательно", "Optional", "Необов’язково")
                      : "",
                  form.key, sizeof form.key, true);
        if (online_kind(provider) == 1)
            field("##folder", "Folder ID", "", form.model, sizeof form.model);
        else if (online_kind(provider) <= 10)
            field("##model", tr("Модель", "Model", "Модель"),
                  tr("Выбрать или ввести ID", "Select or type an ID", "Обрати або ввести ID"), form.model,
                  sizeof form.model, false, true);
        at(0, y + 1);
        PushTextWrapPos(15 + w);
        TextColored(muted, "%s",
                    tr("Сервис получит текст и может списать средства.",
                       "The service receives text and may charge you.",
                       "Сервіс отримає текст. Можлива оплата."));
        PopTextWrapPos();
        bool active = net[7] == provider && net[8] == provider;
        if (button(y + 48, tr("Сохранить подключение", "Save connection", "Зберегти підключення"))) {
            bool needsKey = online_kind(provider) < 8 || online_kind(provider) == 11 ||
                            online_kind(provider) == 12 || online_kind(provider) == 13;
            if ((needsKey && !form.key[0]) || !form.url[0] ||
                (online_kind(provider) >= 2 && online_kind(provider) <= 10 && !form.model[0])) {
                online_form(provider, &form, 5);
            } else {

                if (save()) {
                    online_form(provider, &form, 4);
                    hubPanel = true;
                }
            }
        }
        if (nav(y + 89, tr("Дополнительно", "Advanced", "Додатково")))
            advancedPanel = true;
    }
    PopStyleVar(2);
}
