// Small, single-colour vector marks use the same DX9 draw list as the controls.
// IDs 0..8 are persisted in commands.json. New symbols must not renumber them.
enum class Icon : unsigned {
    Folder, Wallet, Message, Car, Home, People, Case, Pin, Star,
    Book, Back, Search, Close, Plus, Pencil, Trash, Tick, Down, Right,
    Connections, Arrow, Spark, Sliders, Insert, Lock, None
};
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
    auto d = ImGui::GetWindowDrawList();
    x = std::round(x);
    y = std::round(y);
    auto p = [=](float dx,float dy) { return ImVec2{x+dx,y+dy}; };
    auto stroke = [&](float a,float b,float c,float e) {
        d->AddLine(p(a,b),p(c,e),color,1.55f);
    };
    auto dot = [&](float a,float b,float r=1.35f) { d->AddCircleFilled(p(a,b),r,color,12); };
    auto box = [&](float a,float b,float c,float e,float r=2) {
        d->AddRect(p(a,b),p(c,e),color,r,0,1.5f);
    };
    switch (shape) {
    case Icon::Connections:
        for (int dy : {-6,6}) { stroke(-5,0,6,dy); dot(6,dy,2.6f); }
        dot(-5,0,3.2f); break;
    case Icon::Folder:
        stroke(-7,-5,-2,-5); stroke(-2,-5,0,-3); box(-7,-3,8,6); break;
    case Icon::Wallet:
        box(-7,-4,7,6); stroke(-6,-4,3,-7); stroke(3,-7,4,-4);
        d->AddRectFilled(p(1,-1),p(8,3),color,1.5f); break;
    case Icon::Message:
        box(-7,-6,8,5,4); stroke(-4,4,-5,7); stroke(-5,7,0,4);
        for (int i : {-3,0,3}) dot(i,-1,.88f);
        break;
    case Icon::Car:
        box(-8,-1,9,5,2); stroke(-6,-1,-4,-6); stroke(-4,-6,4,-6); stroke(4,-6,6,-1);
        for (int i : {-1,1}) { stroke(6*i,5,6*i,7); stroke(4*i,2,6*i,2); }
        break;
    case Icon::Home:
        stroke(-8,0,0,-7); stroke(0,-7,8,0); stroke(-6,-1,-6,6); stroke(6,-1,6,6);
        stroke(-6,6,6,6); stroke(0,6,0,2); break;
    case Icon::People:
        d->AddCircle(p(-2,-3),3,color,16,1.5f);
        d->AddBezierCubic(p(-8,6),p(-8,0),p(4,0),p(4,6),color,1.55f);
        d->AddBezierCubic(p(3,-6),p(7,-6),p(7,0),p(3,0),color,1.55f);
        d->AddBezierQuadratic(p(5,2),p(8,3),p(8,6),color,1.55f); break;
    case Icon::Case:
        box(-7,-4,8,6); box(-3,-7,4,-3); stroke(-7,0,7,0); stroke(0,0,0,2); break;
    case Icon::Pin:
        d->PathArcTo(p(0,-2),5.5f,IM_PI*.78f,IM_PI*2.22f,18);
        d->PathLineTo(p(0,8)); d->PathStroke(color,ImDrawFlags_Closed,1.55f); dot(0,-2,1.8f); break;
    case Icon::Star:
        for (int i=0;i<10;++i) {
            const float a = IM_PI*(i*.2f-.5f), r = i%2 ? 3.9f : 8.f;
            d->PathLineTo(p(std::cos(a)*r,std::sin(a)*r));
        }
        d->PathStroke(color,ImDrawFlags_Closed,1.5f); break;
    case Icon::Book:
        for (int sign : {-1,1}) {
            stroke(0,-5,7*sign,-7); stroke(7*sign,-7,7*sign,5); stroke(7*sign,5,0,7);
            stroke(2*sign,-2,5*sign,-3); stroke(2*sign,1,5*sign,0);
        }
        stroke(0,-5,0,7); break;
    case Icon::Back: stroke(-6,0,6,0); stroke(-6,0,-1,-5); stroke(-6,0,-1,5); break;
    case Icon::Search: d->AddCircle(p(-1.5f,-1.5f),5.3f,color,24,1.7f); stroke(2,2,7,7); break;
    case Icon::Close: stroke(-4,-4,4,4); stroke(-4,4,4,-4); break;
    case Icon::Plus: stroke(-6,0,6,0); stroke(0,-6,0,6); break;
    case Icon::Pencil:
        stroke(-6,6,-5,2); stroke(-5,2,3,-6); stroke(3,-6,6,-3); stroke(6,-3,-2,5);
        stroke(-2,5,-6,6); stroke(1,-4,4,-1); break;
    case Icon::Trash:
        stroke(-6,-4,6,-4); stroke(-2,-6,2,-6); stroke(-4,-4,-3,6);
        stroke(4,-4,3,6); stroke(-3,6,3,6); stroke(0,-1,0,3); break;
    case Icon::Tick: stroke(-6,0,-2,4); stroke(-2,4,6,-4); break;
    case Icon::Down: stroke(-4,-2,0,2); stroke(0,2,4,-2); break;
    case Icon::Right: stroke(-2,-4,2,0); stroke(2,0,-2,4); break;
    case Icon::Arrow: stroke(-6,0,6,0); stroke(2,-4,6,0); stroke(2,4,6,0); break;
    case Icon::Spark:
        for (int i : {-1,1}) for (int j : {-1,1})
            d->AddBezierQuadratic(p(-2,1+7*i),p(-2,1),p(-2+7*j,1),color,1.4f);
        stroke(4,-5,8,-5); stroke(6,-7,6,-3); break;
    case Icon::Sliders:
        for (int i : {-1,1}) {
            stroke(-7,i*3,i*3-2,i*3); stroke(i*3+2,i*3,7,i*3);
            d->AddCircle(p(i*3,i*3),2,color,12,1.55f);
        }
        break;
    case Icon::Insert:
        stroke(6,-5,6,2); stroke(6,2,-6,2); stroke(-6,2,-2,-2); stroke(-6,2,-2,6); break;
    case Icon::Lock:
        box(-5,-1,6,7); d->PathArcTo(p(0,-1),3.5f,IM_PI,IM_PI*2,12);
        d->PathStroke(color,0,1.6f); break;
    case Icon::None: break;
    }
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
