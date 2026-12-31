constexpr ImU32 white = IM_COL32(248,246,255,255), lilac = IM_COL32(193,163,255,255);
constexpr ImU32 soft = IM_COL32(175,166,200,255), quiet = IM_COL32(139,129,169,255);
constexpr ImU32 line = IM_COL32(67,56,89,255), red = IM_COL32(255,144,167,255);
constexpr ImU32 paper = IM_COL32(29,24,43,255);
constexpr ImU32 palette[] = {
    lilac, IM_COL32(103,226,187,255), IM_COL32(123,196,255,255),
    IM_COL32(255,187,119,255), IM_COL32(251,146,183,255), IM_COL32(172,159,255,255),
    IM_COL32(200,165,255,255), IM_COL32(247,153,132,255), IM_COL32(244,214,124,255)
};
ImU32 tint(ImU32 color, int alpha) {
    return (color & ~IM_COL32_A_MASK) | (ImU32(alpha) << IM_COL32_A_SHIFT);
}
ImU32 categoryColor(unsigned icon, const std::string &name) {
    // Unclassified categories keep a stable colour across searches and reordering.
    return palette[icon && icon < IM_ARRAYSIZE(palette) ? icon : ImHashStr(name.c_str()) % IM_ARRAYSIZE(palette)];
}
void gradient(ImVec2 a, ImVec2 b, ImU32 left, ImU32 right, float radius, ImDrawFlags corners = 0) {
    auto d = ImGui::GetWindowDrawList();
    const int first = d->VtxBuffer.Size;
    d->AddRectFilled(a,b,left,radius,corners);
    ImGui::ShadeVertsLinearColorGradientKeepAlpha(d,first,d->VtxBuffer.Size,a,b,left,right);
}
void symbol(Icon shape, float x, float y, ImU32 color) {
    if (unsigned(shape) < IM_ARRAYSIZE(symbols))
        centeredIcon(ImGui::GetWindowDrawList(), {x,y}, symbols[unsigned(shape)], color);
}

float textWidth(const char *s) { return ImGui::CalcTextSize(s).x; }
void label(float x, float mid, ImU32 color, const char *s) {
    ImGui::GetWindowDrawList()->AddText({std::round(x),std::floor(mid-ImGui::GetFontSize()*.5f)},color,s);
}
void tip(const char *s) {
    if (s && ImGui::IsItemHovered(ImGuiHoveredFlags_DelayNormal)) {
        ImGui::BeginTooltip();
        ImGui::PushTextWrapPos(270);
        ImGui::TextUnformatted(s);
        ImGui::PopTextWrapPos();
        ImGui::EndTooltip();
    }
}
enum class Tone { Plain, Soft, Primary, Delete, Danger };
bool action(const char *id, ImVec2 at, float width, float height, Icon icon, const char *title = nullptr,
            Tone tone = Tone::Plain, const char *help = nullptr) {
    using namespace ImGui;
    SetCursorScreenPos(at);
    const bool clicked = InvisibleButton(id, {width, height});
    const bool hot = IsItemHovered() || IsItemActive();
    const auto end = GetItemRectMax();
    if (!IsItemVisible()) return clicked;
    auto d = GetWindowDrawList();
    const bool disabled = (GetItemFlags() & ImGuiItemFlags_Disabled) != 0;
    const bool danger = tone == Tone::Delete || tone == Tone::Danger;
    ImU32 color = disabled ? quiet : danger ? (hot || tone == Tone::Danger ? red : quiet) :
                  tone == Tone::Plain && !hot ? soft : white;
    if (tone == Tone::Primary && !disabled) {
        gradient(at,end,hot ? IM_COL32(165,112,255,255) : IM_COL32(147,93,248,255),
                 hot ? IM_COL32(130,87,242,255) : IM_COL32(115,72,223,255),8);
        d->AddRect(at,end,IM_COL32(225,202,255,88),8);
    } else if (tone == Tone::Soft || tone == Tone::Primary || tone == Tone::Danger) {
        d->AddRectFilled(at,end,danger ? tint(red, hot ? 56 : 26) : tint(lilac, hot ? 50 : 25),8);
        d->AddRect(at,end,tint(danger ? red : lilac,hot ? 105 : 50),8);
    } else if (hot) {
        d->AddRectFilled(at,end,tint(danger ? red : lilac,38),7);
    }
    const float tw = title ? textWidth(title) : 0;
    const float mid = at.y + height*.5f + int(IsItemActive());
    const float gap = title && icon != Icon::None ? 23.f : 0;
    const float x = at.x+(width-tw-gap)*.5f;
    if (icon != Icon::None) symbol(icon,x + (title ? 8 : 0),mid,color);
    if (title) label(x+gap,mid,color,title);
    tip(help);
    return clicked;
}
