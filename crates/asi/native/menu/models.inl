extern "C" void model_info(unsigned *);
extern "C" void model_action(unsigned);
bool panel = false;
void modelMark(ImDrawList *, ImVec2, unsigned, bool);
void hardwareIcon(ImDrawList *draw, ImVec2 center, bool gpu, float scale = 1.f) {
    auto at = [&](float dx, float dy) { return ImVec2(center.x + dx * scale, center.y + dy * scale); };
    constexpr float x = 0, y = 0;
    constexpr ImU32 green = IM_COL32(153, 219, 168, 255);
    auto chip = [&](ImU32 col) {
        for (int i = -1; i <= 1; i++) {
            draw->AddLine(at(x - 13, y + 5 * i), at(x + 13, y + 5 * i), col, 1.7f);
            draw->AddLine(at(x + 5 * i, y - 13), at(x + 5 * i, y + 13), col, 1.7f);
        }
        draw->AddRectFilled(at(x - 9, y - 9), at(x + 9, y + 9), IM_COL32(44, 34, 68, 255), 3);
        draw->AddRect(at(x - 9, y - 9), at(x + 9, y + 9), col, 3, 0, 1.6f);
        draw->AddRectFilled(at(x - 5, y - 5), at(x + 5, y + 5), col, 2);
    };
    auto card = [&]() {
        draw->AddRect(at(x - 15, y - 9), at(x + 15, y + 9), green, 3, 0, 1.8f);
        draw->AddLine(at(x - 18, y - 12), at(x - 18, y + 11), green, 1.7f);
        draw->AddLine(at(x - 10, y + 12), at(x + 4, y + 12), green, 2);
        for (float dx : {-6.f, 6.f}) {
            draw->AddCircle(at(x + dx, y), 4.6f * scale, green, 16, 1.2f);
            for (int i = 0; i < 5; i++) {
                float angle = i * 1.256637f;
                draw->AddLine(at(x + dx, y), at(x + dx + cosf(angle) * 3.6f, y + sinf(angle) * 3.6f), green,
                              1.35f);
            }
        }
    };
    if (gpu)
        card();
    else
        chip(IM_COL32(194, 164, 255, 255));
}
#include "online.inl"
constexpr float sideGap = 8;
unsigned modelData[7]{};
float sideWidth() {
    return onlinePanel ? 480.f
                       : std::clamp(ImGui::GetIO().DisplaySize.x - 448.f - sideGap - 8.f, 286.f, 336.f);
}
bool compactPanel() { return ImGui::GetIO().DisplaySize.x < (onlinePanel ? 952 : 750); }
const char *profileLabel() {
    online_stats(provider, net);
    if (net[7] || net[8])
        return tr("Онлайн", "Online", "Онлайн", "在线");
    switch (modelData[0]) {
    case 1:
    case 3:
        return tr("Проверка…", "Checking…", "Перевірка…", "检查中…");
    case 2:
        return tr("Загрузка…", "Downloading…", "Завантаження…", "下载中…");
    case 4:
        return tr("На видеокарте", "On GPU", "На відеокарті", "GPU");
    case 5:
        return tr("На паузе", "Paused", "Призупинено", "已暂停");
    default:
        return tr("На процессоре", "On CPU", "На процесорі", "CPU");
    }
}
// Vector status marks share the same scale as the card text.
void modelMark(ImDrawList *draw, ImVec2 center, unsigned state, bool active) {
    auto at = [&](float x, float y) { return ImVec2(center.x + x, center.y + y); };
    constexpr ImU32 violet = IM_COL32(173, 128, 255, 255), amber = IM_COL32(252, 193, 111, 255);
    if (active) {
        draw->AddCircleFilled(center, 8, IM_COL32(143, 89, 240, 255), 24);
        draw->AddLine(at(-4, 0), at(-1, 3), IM_COL32_WHITE, 1.8f);
        draw->AddLine(at(-1, 3), at(4, -3), IM_COL32_WHITE, 1.8f);
    } else if (state == 5) {
        for (float dx : {-3.f, 3.f})
            draw->AddRectFilled(at(dx - 1.6f, -6), at(dx + 1.6f, 6), violet, 1);
    } else if (state >= 6) {
        draw->AddTriangle(at(0, -8), at(-8, 6), at(8, 6), amber, 1.7f);
        draw->AddLine(at(0, -3), at(0, 1), amber, 1.7f);
        draw->AddCircleFilled(at(0, 3.5f), 1, amber, 12);
    } else if (state) {
        const bool known = state == 2 && modelData[2];
        float start = known ? -1.5708f : float(fmod(ImGui::GetTime(), 2.0) * 3.14159);
        float fill = known ? std::clamp(float(modelData[1]) / modelData[2], .03f, 1.f) : .68f;
        draw->AddCircle(center, 7, IM_COL32(163, 128, 220, 70), 24, 2);
        draw->PathArcTo(center, 7, start, start + 6.28318f * fill, 24);
        draw->PathStroke(violet, 0, 2);
    } else if (modelData[5]) {
        draw->AddLine(at(0, -7), at(0, 2), violet, 1.6f);
        for (float side : {-1.f, 1.f}) {
            draw->AddLine(at(0, 2), at(4 * side, -2), violet, 1.6f);
            draw->AddLine(at(6 * side, 3), at(6 * side, 6), violet, 1.6f);
        }
        draw->AddLine(at(-6, 6), at(6, 6), violet, 1.6f);
    }
}
void modelPanel() {
    using namespace ImGui;
    auto size = GetIO().DisplaySize;
    float width = compactPanel() ? std::min(size.x - 12, onlinePanel ? 480.f : 348.f) : sideWidth();
    float cx = compactPanel() ? size.x * .5f : size.x * .5f + (448.f + sideGap) * .5f;
    float height = onlinePanel ? onlineHeight() : modelData[0] == 4 ? 366.f : 440.f;
    float center =
        std::clamp(size.y * .5f + menuOffset.y, height * .5f, std::max(height * .5f, size.y - height * .5f));
    SetNextWindowPos({cx + menuOffset.x, center}, ImGuiCond_Always, {.5f, .5f});
    SetNextWindowSize({width, height});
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
    const char *title = !onlinePanel    ? tr("Модель перевода", "Translation model", "Модель перекладу", "翻译模型")
                        : hubPanel      ? tr("Подключения", "Connections", "Підключення", "连接")
                                        : tr("Подключение", "Connection", "Підключення", "连接");
    draw->AddText(heading, heading->FontSize, at(onlinePanel ? 42 : 16, 14), IM_COL32_WHITE, title);
    if (onlinePanel) {
        SetCursorPos({10, 10});
        if (InvisibleButton("##back", {27, 30})) {
            if (!hubPanel)
                hubPanel = true;
            else {
                onlinePanel = false;
                panel = false;
            }
        }
        for (float k : {-5.f, 5.f})
            draw->AddLine(at(27, 25 + k), at(22, 25), violet, 1.7f);
    }
    SetCursorPos({width - 42, 10});
    if (InvisibleButton("##dismiss", {31, 30}))
        panel = false;
    for (float k : {-4.f, 4.f})
        draw->AddLine(at(width - 31, 25 - k), at(width - 23, 25 + k), IsItemHovered() ? IM_COL32_WHITE : soft,
                      1.7f);
    if (onlinePanel) {
        onlineSettings(w);
        End();
        PopStyleVar();
        return;
    }
    bool isOnline = net[7] || net[8];
    float oy = height - 67;
    SetCursorPos({15, oy});
    if (InvisibleButton("##online", {w, 53})) {
        onlinePanel = true;
        hubPanel = true;
        if (isOnline)
            provider = net[7] ? net[7] : net[8];
        online_form(provider, &form, 0);
        if (isOnline)
            online_form(provider, &form, 4);
    }
    draw->AddRectFilled(at(15, oy), at(width - 15, oy + 53),
                        isOnline || IsItemHovered() ? IM_COL32(49, 33, 78, 255) : IM_COL32(35, 29, 50, 255),
                        10);
    if (isOnline)
        draw->AddRect(at(15, oy), at(width - 15, oy + 53), IM_COL32(144, 98, 232, 240), 10, 0, 1.25f);
    auto globe = at(43, oy + 26);
    draw->AddCircle(globe, 11, violet, 24, 1.6f);
    draw->AddEllipse(globe, {5, 11}, violet, 0, 24, 1.4f);
    draw->AddLine(at(32, oy + 26), at(54, oy + 26), violet, 1.4f);
    label(69, oy + 7, tr("Онлайн", "Online", "Онлайн", "在线"));
    label(69, oy + 27,
          isOnline ? providerName(net[7] ? net[7] : net[8]) : tr("Через API", "Via API", "Через API", "通过 API"),
          violet);
    chevron(at(width - 34, oy + 26), true);
    auto local = []() {
        online_form(provider, &form, 0);
        form.incoming = form.outgoing = 0;
        online_form(provider, &form, 1);
    };
    unsigned phase = modelData[0];
    bool running = phase == 4, busy = phase > 0 && phase < 4;
    auto box = [&](float y, float h, bool active) {
        active = active && !isOnline;
        draw->AddRectFilled(at(15, y), at(width - 15, y + h),
                            active ? IM_COL32(49, 33, 78, 255) : IM_COL32(35, 29, 50, 255), 10);
        if (active)
            draw->AddRect(at(15, y), at(width - 15, y + h), IM_COL32(144, 98, 232, 240), 10, 0, 1.25f);
        if (active || y > 100)
            modelMark(draw, at(width - 34, y + 19), phase, active);
    };
    // The cards show the active engine, not merely the last download request.
    box(49, 83, !running);
    hardwareIcon(draw, at(43, 78), false);
    label(69, 58, tr("На процессоре", "On CPU", "На процесорі", "CPU"));
    label(69, 80, "Firefox  ·  CPU", violet);
    label(27, 105,
          tr("Мало памяти, без видеокарты", "Low memory, no GPU needed", "Мало пам’яті, без відеокарти", "内存占用低，无需显卡"),
          soft);
    SetCursorPos({15, 49});
    if (InvisibleButton("##fast", {w, 83}) && (phase || net[7] || net[8])) {
        local();
        model_action(3);
    }
    if (IsItemHovered())
        SetTooltip("Firefox Translations · fxtranslate 0.5.1\n%s",
                   tr("Использует процессор", "Runs on CPU", "Працює на процесорі", "使用 CPU 运行"));
    box(142, 141, running);
    hardwareIcon(draw, at(43, 171), true);
    label(69, 151, tr("На видеокарте", "On GPU", "На відеокарті", "GPU"));
    label(69, 173, "MADLAD · NVIDIA", green);
    float right = width - 29;
    draw->AddRectFilled(at(right - 40, 171), at(right, 193), IM_COL32(57, 92, 65, 215), 6);
    label(right - 33, 173, "GPU", IM_COL32(174, 245, 177, 255));
    draw->AddLine(at(28, 202), at(right, 202), IM_COL32(115, 98, 148, 104));
    float col = width * .5f + 6;
    draw->AddLine(at(col - 12, 213), at(col - 12, 270), IM_COL32(115, 98, 148, 104));
    char temp[180];
    bool measured = running && modelData[4];
    if (measured)
        snprintf(temp, sizeof temp, tr("%u мс", "%u ms", "%u мс", "%u ms"), modelData[4]);
    else
        strcpy_s(temp, "—");
    draw->AddText(heading, heading->FontSize, at(28, 214), IM_COL32_WHITE, temp);
    draw->AddText(heading, heading->FontSize, at(col, 214), IM_COL32_WHITE, tr("~3 ГБ", "~3 GB", "~3 ГБ", "~3 GB"));
    label(28, 243, tr("На вашем ПК", "On your PC", "На вашому ПК", "在你的电脑上"), soft);
    label(col, 243, tr("Видеопамять", "VRAM", "Відеопам’ять", "显存"), soft);
    SetCursorPos({15, 142});
    bool selectable = enabled && !running && !busy;
    if (InvisibleButton("##gpu", {w, 141}) && (selectable || running)) {
        local();
        if (selectable)
            model_action(1);
    }
    if (IsItemHovered()) {
        if (selectable) {
            SetMouseCursor(ImGuiMouseCursor_Hand);
            draw->AddRect(at(15, 142), at(width - 15, 283), green, 10, 0, 1.5f);
        }
        BeginTooltip();
        TextUnformatted("MADLAD-400 3B · CTranslate2 4.9.5");
        TextUnformatted("INT8 / FP16 · CUDA 12.8");
        if (phase >= 6)
            TextUnformatted(tr("Нажмите, чтобы повторить", "Click to retry", "Натисніть, щоб повторити", "点击重试"));
        EndTooltip();
    }
    if (running) {
        End();
        PopStyleVar();
        return;
    }
    SetCursorPos({16, 298});
    PushTextWrapPos(width - 15);
    if (phase == 2) {
        float fraction = modelData[2] ? float(modelData[1]) / modelData[2] : 0;
        Text("%.0f / %.0f %s  ·  %.0f%%", modelData[1] / 1e6, modelData[2] / 1e6, tr("МБ", "MB", "МБ", "MB"),
             fraction * 100);
        ProgressBar(fraction, {w - 2, 5}, "");
        if (modelData[3])
            TextColored(muted, tr("Осталось ~%u:%02u", "~%u:%02u left", "Залишилось ~%u:%02u", "剩余 ~%u:%02u"),
                        modelData[3] / 60, modelData[3] % 60);
    } else {
        const char *message = nullptr;
        switch (phase) {
        case 1:
        case 3:
            message = tr("Проверяем файлы и запускаем модель…", "Checking files and starting the model…",
                         "Перевіряємо файли й запускаємо модель…", "正在检查文件并启动模型…");
            break;
        case 5:
            message = tr("Загрузка на паузе.", "Paused.", "Завантаження на паузі.", "已暂停。");
            break;
        case 6:
            message = tr("Нужна совместимая NVIDIA с драйвером и 4 ГБ памяти.",
                         "Requires a compatible NVIDIA GPU with a driver and 4 GB of VRAM.",
                         "Потрібна NVIDIA з драйвером і 4 ГБ пам’яті.", "需要兼容的 NVIDIA 显卡、驱动程序和 4 GB 显存。");
            break;
        case 7:
            message = tr("Загрузка прервалась. Проверьте соединение.",
                         "Download interrupted. Check your connection.", "Перевірте з’єднання.", "下载中断，请检查网络连接。");
            break;
        case 8:
            message = tr("Недостаточно места на диске.", "Not enough free disk space.",
                         "Недостатньо місця на диску.", "磁盘空间不足。");
            break;
        case 9:
        case 10:
            message = tr("Файлы модели нужно докачать.", "Some model files need downloading.",
                         "Потрібно довантажити файли.", "部分模型文件需要下载。");
            break;
        case 11:
            message =
                tr("Не удалось запустить MADLAD. Перевод работает на процессоре.",
                   "MADLAD failed to start. Using CPU.", "Не вдалося запустити MADLAD. Працює процесор.", "MADLAD 启动失败，改用 CPU。");
            break;
        default:
            message = !enabled ? tr("Сначала включите перевод.", "Enable translation first.",
                                    "Спочатку ввімкніть переклад.", "请先启用翻译。")
                      : modelData[5]
                          ? tr("Загрузка продолжится в фоне.", "Downloads in the background while you play.",
                               "Завантаження триватиме у фоні.", "下载将在后台继续。")
                          : tr("Файлы на компьютере. Интернет не нужен.", "Installed. Works offline.",
                               "Файли на комп’ютері. Інтернет не потрібен.", "已安装，可离线使用。");
        }
        TextColored(muted, "%s", message);
    }
    PopTextWrapPos();
    if (enabled && !phase && modelData[5]) {
        SetCursorPos({16, 343});
        TextColored(muted, tr("Скачать %.2f ГБ", "Download %.2f GB", "Завантажити %.2f ГБ", "下载 %.2f GB"),
                    modelData[5] / 1e9);
    }
    if (phase == 2 || phase == 5) {
        SetCursorPos({width - 100, 330});
        if (Button(phase == 5 ? tr("Продолжить", "Resume", "Продовжити", "继续") : tr("Пауза", "Pause", "Пауза", "暂停"),
                   {87, 28}))
            model_action(phase == 5 ? 1 : 2);
    }
    End();
    PopStyleVar();
}
