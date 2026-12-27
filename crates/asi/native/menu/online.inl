struct OnlineForm {
    unsigned incoming, outgoing, backup, tokens, format, completion;
    char url[512], key[1024], model[256];
};
extern "C" bool online_form(unsigned, OnlineForm *, unsigned);
extern "C" void online_stats(unsigned, unsigned *);
bool onlinePanel = false;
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
extern unsigned modelData[7];
bool hubPanel = true;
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
extern "C" unsigned gpu_status(bool);
extern "C" bool gpu_command(char *, size_t);
int gpuFixture = 0;
bool gpuHelp = false;
float helpHeight() { return modelData[0] == 4 ? 0.f : gpuHelp ? 142.f : 39.f; }
HubEntry entries[49]{};
size_t entryCount = 0;
bool languageModel(unsigned kind) { return kind >= 2 && kind <= 10; }
bool customServer(unsigned kind) { return kind == 7 || kind == 10 || kind == 14; }
float onlineHeight() {
    if (hubPanel)
        return (entryCount ? 372.f : 348.f) + helpHeight();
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
            auto route = hub.path[index] == ~0u ? (index < 6 ? hub.incoming : hub.outgoing) : hub.path[index];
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
        const unsigned inherited = index < 6 ? hub.incoming : hub.outgoing;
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
                modelMark(list, {end.x - 17, center}, 0, true);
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
            panel = onlinePanel = true;
            hubPanel = false;
            provider = 16;
            online_form(provider, &form, 0);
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
                    provider = i;
                    online_form(provider, &form, 0);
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
    auto save = [&]() { return online_form(provider, &form, 1); };
    if (hubPanel) {
        online_hub(&hub, false);
        if (gpuFixture == 42 || gpuFixture == 43)
            hub.local = 1;
        Hub before = hub;
        const float half = (w - 10) * .5f, gpuX = half + 10;
        const unsigned phase = modelData[0];
        auto card = [&](float x, const char *title, bool selected) {
            d->AddRectFilled(pt(x, 47), pt(x + half, 168),
                             selected ? IM_COL32(49, 33, 78, 255) : IM_COL32(35, 29, 50, 255), 10);
            if (selected)
                d->AddRect(pt(x, 47), pt(x + half, 168), IM_COL32(144, 98, 232, 240), 10, 0, 1.4f);
            hardwareIcon(d, pt(x + 24, 66), x == gpuX, .7f);
            d->AddText(pt(x + 45, 57), IM_COL32_WHITE, title);
            if (selected)
                modelMark(d, pt(x + half - 19, 66), phase, true);
        };
        auto caption = [&](float x, const char *text) {
            d->AddText(pt(x + (half - CalcTextSize(text).x) * .5f, 134), violet, text);
        };
        card(0, tr("На процессоре", "CPU translation", "На процесорі", "CPU 翻译"), !hub.local);
        d->AddText(pt(12, 82), soft, tr("Для большинства ПК", "Works on most PCs", "Для більшості ПК", "适用于大多数电脑"));
        d->AddText(pt(12, 100), soft, tr("Видеокарта не нужна", "No GPU needed", "Відеокарта не потрібна", "无需显卡"));
        if (!hub.local)
            caption(0, tr("Выбрано", "Selected", "Вибрано", "已选择"));
        else if (button(10, 127, half - 20, 31, tr("Выбрать процессор", "Use CPU", "Вибрати процесор", "使用 CPU")))
            hub.local = 0;
        if (IsMouseHoveringRect(pt(0, 47), pt(half, 123)) && IsWindowHovered())
            SetTooltip("Firefox Translations");

        card(gpuX, tr("Видеокарта NVIDIA", "NVIDIA GPU", "Відеокарта NVIDIA", "NVIDIA 显卡"), hub.local);
        char detail[160]{}, action[96]{};
        const char *first = tr("Нужно 4 ГБ видеопамяти", "Requires 4 GB of VRAM", "Потрібно 4 ГБ відеопам’яті", "需要 4 GB 显存");
        const char *second = tr("На диске нужно 5 ГБ", "5 GB free disk space", "На диску потрібно 5 ГБ", "需要 5 GB 可用磁盘空间");
        bool busy = phase == 1 || phase == 3;
        const unsigned status = gpuFixture ? (gpuFixture == 44 ? 3 : 2)
                                : phase >= 1 && phase <= 4 ? 2 : gpu_status(false);
        bool failed = status >= 3;
        if (phase == 2) {
            float ratio = modelData[2] ? std::min(1.f, float(modelData[1]) / modelData[2]) : 0;
            snprintf(detail, sizeof detail, "%.2f / %.2f %s  ·  %.0f%%", modelData[1] / 1e9,
                     modelData[2] / 1e9, tr("ГБ", "GB", "ГБ", "GB"), ratio * 100);
            first = detail;
            second = "";
            d->AddRectFilled(pt(gpuX + 12, 107), pt(w - 12, 112), IM_COL32(77, 57, 110, 255), 3);
            if (ratio > 0)
                d->AddRectFilled(pt(gpuX + 12, 107), pt(gpuX + 12 + (half - 24) * ratio, 112), violet, 3);
        } else if (phase == 4) {
            first = tr("Занимает ~3 ГБ видеопамяти", "Uses ~3 GB of VRAM", "Займає ~3 ГБ відеопам’яті", "占用约 3 GB 显存");
            if (modelData[4]) {
                snprintf(detail, sizeof detail, tr("Перевод за %u мс", "Translation in %u ms", "Переклад за %u мс", "%u 毫秒完成翻译"),
                         modelData[4]);
                second = detail;
            } else
                second = tr("Время перевода —", "Translation time —", "Час перекладу —", "翻译耗时 —");
        } else if (phase == 5)
            second = tr("Загрузка на паузе", "Download paused", "Завантаження на паузі", "下载已暂停");
        else if (phase == 6)
            second = tr("Проверьте драйвер NVIDIA", "Check the NVIDIA driver", "Перевірте драйвер NVIDIA", "请检查 NVIDIA 驱动");
        else if (phase == 7)
            second = tr("Проверьте соединение", "Check your connection", "Перевірте з’єднання", "请检查网络连接");
        else if (phase == 8)
            second = tr("Освободите 5 ГБ на диске", "Free up 5 GB of disk space", "Звільніть 5 ГБ на диску", "请释放 5 GB 磁盘空间");
        else if (phase == 9 || phase == 10)
            second = tr("Нужна докачка файлов", "Some files are missing", "Потрібно докачати файли", "部分文件缺失");
        else if (phase >= 11)
            second = tr("Не удалось запустить", "Could not start the model", "Не вдалося запустити", "无法启动模型");
        else if (!modelData[5])
            second = tr("Модель установлена", "Model installed", "Модель встановлено", "模型已安装");
        if (failed) {
            first = status == 3 ? tr("NVIDIA недоступна", "NVIDIA GPU unavailable", "NVIDIA недоступна", "NVIDIA 显卡不可用")
                                : tr("Сбой проверки", "GPU check failed", "Збій перевірки", "显卡检查失败");
            second = tr("Выберите процессор", "Use CPU translation", "Виберіть процесор", "改用 CPU 翻译");
        }
        d->AddText(pt(gpuX + 12, 82), soft, first);
        d->AddText(pt(gpuX + 12, 100), failed || phase >= 6 ? IM_COL32(251, 175, 117, 255) : soft, second);
        if (IsMouseHoveringRect(pt(gpuX, 47), pt(w, 123)) && IsWindowHovered())
            SetTooltip("MADLAD-400 3B · SM 7.0+ · 4 %s VRAM%s", tr("ГБ", "GB", "ГБ", "GB"),
                       enabled ? "" : tr("\nСначала включите перевод", "\nEnable translation first",
                                         "\nСпочатку увімкніть переклад", "\n请先启用翻译"));
        if (status < 2)
            caption(gpuX, tr("Проверка видеокарты…", "Checking GPU…", "Перевірка відеокарти…", "正在检查显卡…"));
        else if (failed) {
            if (button(gpuX + 10, 127, half - 20, 31, tr("Проверить снова", "Check again", "Перевірити знову", "重新检查")))
                gpu_status(true);
        } else if (phase == 4 && hub.local)
            caption(gpuX, tr("Работает", "Running", "Працює", "运行中"));
        else if (busy)
            caption(gpuX, tr("Подготовка…", "Preparing…", "Підготовка…", "准备中…"));
        else if (!enabled) {
            if (modelData[5]) {
                snprintf(action, sizeof action, tr("Загрузка: %.2f ГБ", "%.2f GB download", "Завантаження: %.2f ГБ", "下载 %.2f GB"),
                         modelData[5] / 1e9);
                caption(gpuX, action);
            } else
                caption(gpuX, tr("Включите перевод", "Enable translation first", "Увімкніть переклад", "请先启用翻译"));
        } else {
            if (phase == 2) {
                auto pause = tr("Пауза", "Pause", "Пауза", "暂停");
                if (modelData[3])
                    snprintf(action, sizeof action, "%s  ·  ~%u:%02u", pause, modelData[3] / 60, modelData[3] % 60);
                else
                    snprintf(action, sizeof action, "%s", pause);
            } else if (modelData[5])
                snprintf(action, sizeof action, "%s %.2f %s",
                         phase == 5 ? tr("Докачать", "Resume", "Докачати", "继续") : tr("Скачать", "Download", "Завантажити", "下载"),
                         modelData[5] / 1e9, tr("ГБ", "GB", "ГБ", "GB"));
            else
                snprintf(action, sizeof action, "%s", phase >= 6 ? tr("Повторить", "Retry", "Повторити", "重试")
                    : tr("Выбрать видеокарту", "Use GPU", "Вибрати відеокарту", "使用显卡"));
            if (button(gpuX + 10, 127, half - 20, 31, action, phase != 2)) {
                if (hub.local)
                    model_action(phase == 2 ? 2 : 1);
                else
                    hub.local = 1;
            }
        }
        if (failed) {
            label(183, status == 3
                       ? tr("Нужна совместимая NVIDIA с драйвером и 4 ГБ видеопамяти.",
                            "Requires a compatible NVIDIA GPU, driver and 4 GB of VRAM.",
                            "Потрібна сумісна NVIDIA з драйвером і 4 ГБ відеопам’яті.", "需要兼容的 NVIDIA 显卡、驱动程序和 4 GB 显存。")
                       : tr("Проверка не завершилась. Попробуйте ещё раз.",
                            "The check did not finish. Try again.", "Перевірку не завершено. Спробуйте ще раз.", "检查未完成，请重试。"));
            gpuHelp = false;
        } else if (status == 2 && phase != 4) {
            static double copiedUntil = 0;
            static bool copyFailed = false;
            if (button(0, 177, w, 29, tr("Проблемы с автоматической установкой?",
                                         "Trouble installing automatically?", "Проблеми з автоматичним встановленням?", "自动安装遇到问题？")))
                gpuHelp = !gpuHelp;
            chevron(pt(w - 16, 191), !gpuHelp);
            if (gpuHelp) {
                at(0, 212);
                PushTextWrapPos(15 + w);
                TextColored(muted, "%s", tr(
                    "Скопируйте команду, закройте игру и вставьте её в PowerShell. Нажмите Enter. Файлы сохранятся в папку модели. Запустите игру и выберите NVIDIA.",
                    "Copy the command, close the game and paste it into PowerShell. Press Enter to download the files into the model folder. Restart the game and select NVIDIA.",
                    "Скопіюйте команду, закрийте гру й вставте її в PowerShell. Натисніть Enter. Файли збережуться в папці моделі. Запустіть гру й виберіть NVIDIA.", "复制命令，关闭游戏并粘贴到 PowerShell 中，按 Enter 将文件下载到模型目录。重新启动游戏并选择 NVIDIA。"));
                PopTextWrapPos();
                auto copy = GetTime() < copiedUntil ?
                    (copyFailed ? tr("Не удалось скопировать", "Copy failed", "Не вдалося скопіювати", "复制失败")
                                : tr("Команда скопирована", "Command copied", "Команду скопійовано", "命令已复制"))
                    : tr("Скопировать команду PowerShell", "Copy PowerShell command", "Скопіювати команду PowerShell", "复制 PowerShell 命令");
                if (button(0, 276, w, 31, copy, true)) {
                    static char command[8192];
                    copyFailed = !gpu_command(command, sizeof command);
                    if (!copyFailed)
                        SetClipboardText(command);
                    copiedUntil = GetTime() + 3;
                }
            }
        } else
            gpuHelp = false;
        offsetY = helpHeight();
        label(178, tr("Онлайн-сервисы", "Online services", "Онлайн-сервіси", "在线服务"));
        auto add = tr("+ Добавить", "+ Add", "+ Додати", "+ 添加");
        bool adding = entryCount ? compactButton(178, add)
                                 : button(0, 205, w, 36, tr("+ Добавить сервис", "+ Add service", "+ Додати сервіс", "+ 添加服务"));
        if (adding) {
            hubPanel = false;
            provider = 16;
            online_form(provider, &form, 0);
        }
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
        const char *status = net[6] ? tr("Не сохранено", "Not saved", "Не збережено", "未保存") : netStatus(net[0]);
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
        if (saved && languageModel(kind)) {
            offset = 181;
            if (button(0, y + 81, offset - 12, 37, tr("Создать копию", "Duplicate", "Створити копію", "创建副本"))) {
                if (unsigned copy = online_clone(provider)) {
                    provider = copy;
                    online_form(provider, &form, 0);
                }
            }
        }
        if (button(offset, y + 81, w - offset, 37,
                   tr("Сохранить подключение", "Save connection", "Зберегти підключення", "保存连接"), true)) {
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
    }
    PopStyleVar(2);
}
