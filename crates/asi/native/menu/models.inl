bool panel = false;
void selectionMark(ImDrawList *, ImVec2);
void cpuIcon(ImDrawList *draw, ImVec2 center) {
    constexpr float scale = .7f;
    auto at = [&](float dx, float dy) { return ImVec2(center.x + dx * scale, center.y + dy * scale); };
    constexpr ImU32 color = IM_COL32(194, 164, 255, 255);
    for (int i = -1; i <= 1; i++) {
        draw->AddLine(at(-13, 5 * i), at(13, 5 * i), color, 1.7f);
        draw->AddLine(at(5 * i, -13), at(5 * i, 13), color, 1.7f);
    }
    draw->AddRectFilled(at(-9, -9), at(9, 9), IM_COL32(44, 34, 68, 255), 3);
    draw->AddRect(at(-9, -9), at(9, 9), color, 3, 0, 1.6f);
    draw->AddRectFilled(at(-5, -5), at(5, 5), color, 2);
}
#include "online.inl"
constexpr float sideGap = 8;
constexpr float sideWidth() { return 480.f; }
bool compactPanel() { return ImGui::GetIO().DisplaySize.x < 952.f; }
const char *profileLabel() {
    online_hub(&hub, false);
    bool cpu = false, api = false;
    for (unsigned i = 0; i < 9; ++i) {
        unsigned slot = hub.path[i] == ~0u ? hub.defaultFor(i) : hub.path[i];
        if (slot) api = true;
        else cpu = true;
    }
    if (!api)
        return providerName(0);
    return cpu ? "CPU + API" : tr("Подключения", "Connections", "Підключення", "连接");
}
void selectionMark(ImDrawList *draw, ImVec2 at) {
    draw->AddCircleFilled(at, 8, IM_COL32(143, 89, 240, 255), 24);
    draw->AddLine({at.x - 4, at.y}, {at.x - 1, at.y + 3}, IM_COL32_WHITE, 1.8f);
    draw->AddLine({at.x - 1, at.y + 3}, {at.x + 4, at.y - 3}, IM_COL32_WHITE, 1.8f);
}
void modelPanel() {
    using namespace ImGui;
    auto size = GetIO().DisplaySize;
    float width = compactPanel() ? std::min(size.x - 12, sideWidth()) : sideWidth();
    float cx = compactPanel() ? size.x * .5f : size.x * .5f + (448.f + sideGap) * .5f;
    if (hubPanel)
        entryCount = online_entries(entries, 49);
    float height = onlineHeight();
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
    const auto soft = GetColorU32(muted), violet = IM_COL32(194, 164, 255, 255);
    const char *title = hubPanel ? tr("Подключения", "Connections", "Підключення", "连接")
                        : creatingConnection ? tr("Новое подключение", "New connection", "Нове підключення", "新连接")
                                             : tr("Подключение", "Connection", "Підключення", "连接");
    draw->AddText(heading, heading->FontSize, at(42, 14), IM_COL32_WHITE, title);
    SetCursorPos({10, 10});
    if (InvisibleButton("##back", {27, 30})) {
        if (!hubPanel)
            hubPanel = true;
        else
            panel = false;
    }
    for (float k : {-5.f, 5.f})
        draw->AddLine(at(27, 25 + k), at(22, 25), violet, 1.7f);
    SetCursorPos({width - 42, 10});
    if (InvisibleButton("##dismiss", {31, 30}))
        panel = false;
    for (float k : {-4.f, 4.f})
        draw->AddLine(at(width - 31, 25 - k), at(width - 23, 25 + k), IsItemHovered() ? IM_COL32_WHITE : soft,
                      1.7f);
    onlineSettings(w);
    End();
    PopStyleVar();
}
