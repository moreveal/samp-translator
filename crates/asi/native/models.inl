extern "C" void model_info(unsigned *);
extern "C" void model_action(unsigned);
bool panel = false;
constexpr float sideGap = 8;
unsigned modelData[7]{};
float sideWidth() { return std::clamp(ImGui::GetIO().DisplaySize.x - 448.f - sideGap - 8.f, 286.f, 336.f); }
bool compactPanel() { return ImGui::GetIO().DisplaySize.x < 750; }
const char *profileLabel() {
    switch (modelData[0]) {
    case 1:
    case 3:
        return tr("Проверка…", "Checking…", "Перевірка…");
    case 2:
        return tr("Загрузка…", "Downloading…", "Завантаження…");
    case 4:
        return tr("Качественный", "Quality", "Якісний");
    case 5:
        return tr("На паузе", "Paused", "Призупинено");
    case 0:
        return tr("Быстрый", "Fast", "Швидкий");
    default:
        return tr("Быстрый · !", "Fast · !", "Швидкий · !");
    }
}
void modelPanel() {
    using namespace ImGui;
    auto size = GetIO().DisplaySize;
    float width = compactPanel() ? std::min(size.x - 12, 348.f) : sideWidth();
    float cx = compactPanel() ? size.x * .5f : size.x * .5f + (448.f + sideGap) * .5f;
    SetNextWindowPos({cx, size.y * .5f}, ImGuiCond_Always, {.5f, .5f});
    SetNextWindowSize({width, 416});
    PushStyleVar(ImGuiStyleVar_WindowPadding, {15, 15});
    Begin("###models", nullptr,
          ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoMove | ImGuiWindowFlags_NoSavedSettings |
              ImGuiWindowFlags_NoScrollWithMouse);
    auto draw = GetWindowDrawList();
    auto origin = GetWindowPos();
    float w = width - 30;
    auto at = [&](float x, float y) { return ImVec2(origin.x + x, origin.y + y); };
    auto label = [&](float x, float y, const char *text, ImU32 color = IM_COL32_WHITE) {
        draw->AddText(at(x, y), color, text);
    };
    const auto soft = GetColorU32(muted), violet = IM_COL32(194, 164, 255, 255),
               green = IM_COL32(153, 219, 168, 255);
    draw->AddText(heading, heading->FontSize, at(16, 14), IM_COL32_WHITE,
                  tr("Модель перевода", "Translation model", "Модель перекладу"));
    SetCursorPos({width - 42, 10});
    if (InvisibleButton("##dismiss", {31, 30}))
        panel = false;
    for (float k : {-4.f, 4.f})
        draw->AddLine(at(width - 31, 25 - k), at(width - 23, 25 + k), IsItemHovered() ? IM_COL32_WHITE : soft,
                      1.7f);
    unsigned phase = modelData[0];
    bool running = phase == 4, busy = phase > 0 && phase < 4;
    auto box = [&](float y, float h, bool active) {
        draw->AddRectFilled(at(15, y), at(width - 15, y + h),
                            active ? IM_COL32(49, 33, 78, 255) : IM_COL32(35, 29, 50, 255), 10);
        if (active)
            draw->AddRect(at(15, y), at(width - 15, y + h), IM_COL32(144, 98, 232, 240), 10, 0, 1.25f);
        if (active) {
            draw->AddCircleFilled(at(width - 34, y + 19), 7, IM_COL32(154, 99, 255, 255));
            draw->AddCircleFilled(at(width - 34, y + 19), 3, IM_COL32_WHITE);
        }
    };
    // The cards show the active engine, not merely the last download request.
    auto chip = [&](float x, float y, ImU32 col) {
        for (int i = -1; i <= 1; i++) {
            draw->AddLine(at(x - 13, y + 5 * i), at(x + 13, y + 5 * i), col, 1.7f);
            draw->AddLine(at(x + 5 * i, y - 13), at(x + 5 * i, y + 13), col, 1.7f);
        }
        draw->AddRectFilled(at(x - 9, y - 9), at(x + 9, y + 9), IM_COL32(44, 34, 68, 255), 3);
        draw->AddRect(at(x - 9, y - 9), at(x + 9, y + 9), col, 3, 0, 1.6f);
        draw->AddRectFilled(at(x - 5, y - 5), at(x + 5, y + 5), col, 2);
    };
    auto card = [&](float x, float y) {
        draw->AddRect(at(x - 15, y - 9), at(x + 15, y + 9), green, 3, 0, 1.8f);
        draw->AddLine(at(x - 18, y - 12), at(x - 18, y + 11), green, 1.7f);
        draw->AddLine(at(x - 10, y + 12), at(x + 4, y + 12), green, 2);
        for (float dx : {-6.f, 6.f}) {
            draw->AddCircle(at(x + dx, y), 4.6f, green, 16, 1.2f);
            for (int i = 0; i < 5; i++) {
                float angle = i * 1.256637f;
                draw->AddLine(at(x + dx, y), at(x + dx + cosf(angle) * 3.6f, y + sinf(angle) * 3.6f), green,
                              1.35f);
            }
        }
    };
    box(49, 83, !running);
    chip(43, 78, violet);
    label(69, 58, tr("Быстрый", "Fast", "Швидкий"));
    label(69, 80, "Firefox  ·  CPU", violet);
    label(27, 105,
          tr("Мало памяти, без видеокарты", "Low memory, no GPU needed", "Мало пам’яті, без відеокарти"),
          soft);
    SetCursorPos({15, 49});
    if (InvisibleButton("##fast", {w, 83}) && phase)
        model_action(3);
    if (IsItemHovered())
        SetTooltip("Firefox Translations · fxtranslate 0.5.1\n%s",
                   tr("Использует процессор", "Runs on CPU", "Працює на процесорі"));
    box(142, 141, running);
    card(43, 171);
    label(69, 151, tr("Качественный", "Quality", "Якісний"));
    label(69, 173, "MADLAD · NVIDIA", green);
    float right = width - 29;
    draw->AddRectFilled(at(right - 40, 171), at(right, 193), IM_COL32(57, 92, 65, 215), 6);
    label(right - 33, 173, "GPU", IM_COL32(174, 245, 177, 255));
    draw->AddLine(at(28, 202), at(right, 202), IM_COL32(115, 98, 148, 104));
    float col = width * .5f + 6;
    draw->AddLine(at(col - 12, 213), at(col - 12, 270), IM_COL32(115, 98, 148, 104));
    char temp[180];
    bool measured = running && modelData[4];
    snprintf(temp, sizeof temp, tr("%s%u мс", "%s%u ms", "%s%u мс"), measured ? "" : "~",
             measured ? modelData[4] : 110);
    draw->AddText(heading, heading->FontSize, at(28, 214), IM_COL32_WHITE, temp);
    draw->AddText(heading, heading->FontSize, at(col, 214), IM_COL32_WHITE, tr("~3 ГБ", "~3 GB", "~3 ГБ"));
    label(28, 243, measured ? tr("На вашем ПК", "On your PC", "На вашому ПК") : "RTX 5070", soft);
    label(col, 243, tr("Видеопамять", "VRAM", "Відеопам’ять"), soft);
    SetCursorPos({15, 142});
    InvisibleButton("##gpu", {w, 141});
    if (IsItemHovered())
        SetTooltip("MADLAD-400 3B · CTranslate2 4.9.5\nINT8 / FP16 · CUDA 12.8\n%s",
                   tr("Одна модель для обоих направлений", "One model for both directions",
                      "Одна модель для обох напрямків"));
    SetCursorPos({16, 298});
    PushTextWrapPos(width - 15);
    if (phase == 2) {
        float fraction = modelData[2] ? float(modelData[1]) / modelData[2] : 0;
        Text("%.0f / %.0f %s  ·  %.0f%%", modelData[1] / 1e6, modelData[2] / 1e6, tr("МБ", "MB", "МБ"),
             fraction * 100);
        ProgressBar(fraction, {w - 2, 5}, "");
        if (modelData[3])
            TextColored(muted, tr("Осталось ~%u:%02u", "~%u:%02u left", "Залишилось ~%u:%02u"),
                        modelData[3] / 60, modelData[3] % 60);
    } else {
        const char *message = nullptr;
        switch (phase) {
        case 1:
        case 3:
            message = tr("Проверяем файлы и запускаем модель…", "Checking files and starting the model…",
                         "Перевіряємо файли й запускаємо модель…");
            break;
        case 4:
            message = tr("MADLAD переводит в обе стороны.", "MADLAD translates both ways.",
                         "MADLAD перекладає в обидва боки.");
            break;
        case 5:
            message = tr("Загрузка приостановлена. Перевод работает на процессоре.",
                         "Paused. Translation continues on CPU.",
                         "Завантаження на паузі. Переклад працює на процесорі.");
            break;
        case 6:
            message = tr("Нужна совместимая NVIDIA с драйвером и 4 ГБ памяти.",
                         "Requires a compatible NVIDIA GPU with a driver and 4 GB of VRAM.",
                         "Потрібна NVIDIA з драйвером і 4 ГБ пам’яті.");
            break;
        case 7:
            message = tr("Загрузка прервалась. Проверьте соединение.",
                         "Download interrupted. Check your connection.", "Перевірте з’єднання.");
            break;
        case 8:
            message = tr("Недостаточно места на диске.", "Not enough free disk space.",
                         "Недостатньо місця на диску.");
            break;
        case 9:
        case 10:
            message = tr("Файлы модели нужно докачать.", "Some model files need downloading.",
                         "Потрібно довантажити файли.");
            break;
        case 11:
            message =
                tr("Не удалось запустить MADLAD. Перевод работает на процессоре.",
                   "MADLAD failed to start. Using CPU.", "Не вдалося запустити MADLAD. Працює процесор.");
            break;
        default:
            message = !enabled ? tr("Сначала включите перевод.", "Enable translation first.",
                                    "Спочатку ввімкніть переклад.")
                      : modelData[5]
                          ? tr("Модель и библиотеки загрузятся в фоне. Можно продолжать играть.",
                               "Downloads in the background while you play.",
                               "Модель та бібліотеки завантажаться у фоні. Можна грати.")
                          : tr("Файлы на компьютере. Интернет не нужен.", "Installed. Works offline.",
                               "Файли на комп’ютері. Інтернет не потрібен.");
        }
        TextColored(muted, "%s", message);
    }
    PopTextWrapPos();
    SetCursorPos({15, 363});
    PushStyleColor(ImGuiCol_Button, ImVec4(.43f, .245f, .81f, 1));
    PushStyleColor(ImGuiCol_ButtonHovered, ImVec4(.53f, .34f, .93f, 1));
    PushStyleColor(ImGuiCol_ButtonActive, accent);
    if (busy || phase == 5) {
        if (Button(phase == 5 ? tr("Продолжить", "Resume", "Продовжити") : tr("Пауза", "Pause", "Пауза"),
                   {(w - 8) / 2, 37}))
            model_action(phase == 5 ? 1 : 2);
        SameLine();
        if (Button(tr("Отменить", "Cancel", "Скасувати"), {(w - 8) / 2, 37}))
            model_action(3);
    } else {
        if (running)
            snprintf(temp, sizeof temp, "%s",
                     tr("Включить быстрый режим", "Switch to CPU", "Перейти на процесор"));
        else if (modelData[5])
            snprintf(temp, sizeof temp,
                     tr("Скачать и включить · %.2f ГБ", "Download & use · %.2f GB", "Завантажити · %.2f ГБ"),
                     modelData[5] / 1e9);
        else
            snprintf(temp, sizeof temp, "%s", tr("Включить MADLAD", "Enable MADLAD", "Увімкнути MADLAD"));
        BeginDisabled(!enabled);
        if (Button(temp, {w, 37}))
            model_action(running ? 3 : 1);
        EndDisabled();
    }
    PopStyleColor(3);
    End();
    PopStyleVar();
}
