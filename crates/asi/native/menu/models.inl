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
const char *hubTitle() {
    return tr("Подключения", "Connections", "Підключення", "连接");
}

void connectionButton(float width, float height) {
    using namespace ImGui;
    // Keep the feature pickers in sync even when the hub is closed.
    online_hub(&hub, false);
    entryCount = online_entries(entries, IM_ARRAYSIZE(entries));
    auto draw = GetWindowDrawList();
    const auto origin = GetCursorScreenPos();
    const float mid = origin.y + height * .5f;
    const float y = std::round(mid - GetTextLineHeight() * .5f);
    if (InvisibleButton("##connections", {width, height})) {
        panel = !panel;
        if (panel) {
            hubPanel = true;
            online_form(provider, &form, 0);
        }
    }
    const bool lit = panel || IsItemHovered();
    const auto end = GetItemRectMax();
    draw->AddRectFilled(origin, end, lit ? IM_COL32(58, 42, 85, 255) : IM_COL32(37, 29, 54, 255), 7);
    draw->AddRect(origin, end, IM_COL32(177, 136, 255, lit ? 136 : 48), 7);
    const auto tint = GetColorU32(accent);
    const ImVec2 node{origin.x + 15, mid};
    for (float dy : {-6.f, 6.f}) {
        const ImVec2 peer{node.x + 11, mid + dy};
        draw->AddLine(node, peer, tint, 1.5f);
        draw->AddCircleFilled(peer, 2.6f, tint);
    }
    draw->AddCircleFilled(node, 3.2f, tint);
    draw->AddText({origin.x + 39, y}, IM_COL32_WHITE, hubTitle());

    // Summarize the available connections, independent of routing or activity.
    const float available = width - 84 - CalcTextSize(hubTitle()).x;
    std::string summary = "Firefox Translations";
    for (size_t i = 0; i < entryCount; ++i) {
        const auto next = summary + "  ·  " + providerName(entries[i].kind);
        if (CalcTextSize(next.c_str()).x + (i + 1 < entryCount ? 36 : 0) > available) {
            summary += "  +" + std::to_string(entryCount - i);
            break;
        }
        summary = next;
    }
    draw->AddText({end.x - 31 - CalcTextSize(summary.c_str()).x, y}, GetColorU32(muted), summary.c_str());
    chevron({end.x - 14, mid}, true);
    if (hoverTip(2))
        showTip(2, tr("Управление сервисами перевода", "Manage translation services",
                      "Керування сервісами перекладу", "管理翻译服务"));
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
    const char *title = hubPanel ? hubTitle()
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
