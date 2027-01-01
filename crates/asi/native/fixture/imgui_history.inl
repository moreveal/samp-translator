// Exercise a real ImDrawList. The fixture compile may supply either
// supported public command layout. No chat class is involved.
namespace room::engine::fixture {
struct Output {
    unsigned passes = 0;
    std::string primary;
    std::vector<unsigned> colors;
    bool shadowAfterText = false;
};
thread_local Output *output = nullptr;
thread_local bool source = false;
thread_local unsigned requests = 0;
unsigned delivery(uintptr_t, const char *s, unsigned n, char *out, unsigned cap, unsigned) {
    ++requests;
    if (std::string(s,n) != "Hello" && std::string(s,n) != "Welcome") return 0;
    strcpy_s(out, cap, "Translated");
    return 10;
}
float *__cdecl size(float *out, const char *s, const char *end, bool hide, float wrap) {
    auto result = ImGui::CalcTextSize(s, end, hide, wrap);
    out[0] = result.x;
    out[1] = result.y;
    return out;
}
void __fastcall basic(void *list, void *, void *font, float px, const float *pos, unsigned color,
                      const char *s, const char *end, float wrap, const void *) {
    if (source) {
        source = false;
    } else if (output) {
        ++output->passes;
        if (color & 0xffffff) {
            output->primary.append(s, end);
            output->colors.push_back(color);
        } else if (!output->primary.empty()) {
            output->shadowAfterText = true;
        }
    }
    static_cast<ImDrawList *>(list)->AddText(static_cast<ImFont *>(font), px,
        {pos[0], pos[1]}, color, s, end, wrap);
}
void __fastcall extra(void *list, void *, void *font, float px, const float *pos, unsigned color,
                      const char *s, const char *end, float wrap, const void *clip, unsigned, unsigned) {
    basic(list, nullptr, font, px, pos, color, s, end, wrap, clip);
}

int check() {
    Host host{};
    host.measure = size;
    constexpr bool extended = sizeof(ImDrawCmd) == 40;
    host.shape = {sizeof(ImDrawCmd), offsetof(ImDrawCmd, ElemCount)};
    static_assert(extended || sizeof(ImDrawCmd) == 64);
    if (extended) host.extended = reinterpret_cast<Extended>(extra);
    else host.standard = reinterpret_cast<Standard>(basic);
    auto frame = std::make_shared<Frame>();
    frame->mode = 1;
    frame->flags = 1;
    auto &first = frame->entries[97];
    first.original = "Where is the airport?";
    first.joined = "Speaker: " + first.original;
    first.display = "Where is it?";
    first.parts = {{0xffffff, L"Where is it?"}};
    auto &second = frame->entries[98];
    second.original = "Visit /help soon";
    second.tagged = "Visit {FFAA00}/help{FFFFFF} soon";
    second.display = "Use /help now";
    second.parts = {{0xffffff, L"Use "}, {0xffaa00, L"/help"}, {0xffffff, L" now"}};
    Matcher m;
    m.update(frame, 1);
    auto list = ImGui::GetWindowDrawList();
    list->PushClipRect({0,0}, {720,400}, false);
    auto font = ImGui::GetFont();
    auto px = ImGui::GetFontSize();
    Output result;
    bool valid = true, measured = true, broken = false;
    auto emit = [&](const char *s, float x, float y, unsigned color = 0xffffffff, int site = 1) {
        auto n = unsigned(strlen(s));
        float extent[2];
        size(extent, s, s+n, false, -1);
        if (measured) m.size(s, s+n, extent);
        Paint p{font, {x,y}, px, color, 0, 0, reinterpret_cast<void *>(uintptr_t(site))};
        if (!broken) {
            output = &result;
            source = true;
            m.paint(host, list, p, s, measured ? s+n : nullptr, 0, nullptr);
            output = nullptr;
            valid &= !source;
            return extent[0];
        }
        Mark a{}, b{};
        valid &= mark(list, host.shape, a);
        host.paint(list, p, s, s+n);
        valid &= mark(list, host.shape, b) && glyphs(list, a, b);
        auto original = list->IdxBuffer[a.indices+1];
        list->IdxBuffer[a.indices+1] = 0xffff;
        output = &result;
        if (m.enabled() && m.accepts(s)) m.draw(host, list, p, s, n, a, b);
        output = nullptr;
        valid &= list->IdxBuffer[a.indices+1] == 0xffff;
        list->IdxBuffer[a.indices+1] = original;
        return extent[0];
    };
    auto outlined = [&](const char *s, float x, float y, unsigned color) {
        for (int dy = -1; dy <= 1; ++dy)
            for (int dx = -1; dx <= 1; ++dx)
                if (dx || dy) emit(s, x+dx, y+dy, 0xff000000, 2);
        return emit(s, x, y, color);
    };
    emit("[12:34:56]", 10, 10);
    emit(first.original.c_str(), 120, 10);
    if (!valid || result.passes) return __LINE__;
    auto start = list->IdxBuffer.Size;
    float x = 120;
    x += outlined("Visit ", x, 30, 0xd0ffffff);
    outlined("/help", x, 30, 0xd000aaff);
    if (result.passes) return __LINE__;
    outlined(" soon", 11, 50, 0xd0ffffff);
    if (!valid || result.primary != second.display || result.passes != result.colors.size()*9 ||
        result.shadowAfterText || result.colors.size() < 3 || result.colors.front() != 0xd0ffffff ||
        std::find(result.colors.begin(), result.colors.end(), 0xd000aaff) == result.colors.end() ||
        list->IdxBuffer[start] != list->IdxBuffer[start+1] ||
        list->IdxBuffer[0] == list->IdxBuffer[1]) return __LINE__;
    result = {};
    emit(first.original.c_str(), 210, 80, 0xffffffff, 3); // unrelated widget, same font and text
    emit("Visit ", 10, 100);
    emit("different", 55, 100);
    if (result.passes) return __LINE__;
    m.update(frame, 2);
    emit(first.original.c_str(), 210, 110);
    if (result.primary != first.display) return __LINE__;
    result = {};
    emit(second.tagged.c_str(), 210, 140);
    if (result.primary != second.display) return __LINE__;
    result = {};
    emit(first.joined.c_str(), 10, 160, 0xff00aaff);
    if (result.primary != "Speaker: " + first.display || result.colors.front() != 0xff00aaff)
        return __LINE__;
    result = {};
    emit("Other: Where is the airport?", 10, 180);
    if (result.passes) return __LINE__;
    // A soft break may consume a source space. An in-line deletion may not.
    auto edge = emit("Visit /help", 10, 160);
    emit("soon", 10+edge, 160);
    if (result.passes) return __LINE__;
    emit("Visit /help", 10, 160);
    emit("soon", 10, 180);
    if (result.primary != second.display) return __LINE__;
    result = {};
    // A cached layout can omit all later measurements and shadows.
    measured = false;
    for (unsigned i = 3; i <= 8; ++i) {
        m.update(frame, i);
        emit(first.original.c_str(), 210, 110);
        emit(second.original.c_str(), 210, 140);
        if (result.primary != first.display + second.display) return __LINE__;
        result = {};
    }
    measured = true;
    // A malformed index range cannot authorize replacing the original.
    broken = true;
    emit(first.original.c_str(), 210, 160);
    broken = false;
    if (result.passes || !valid) return __LINE__;
    auto other = std::make_shared<Frame>(*frame);
    other->entries[99] = first;
    m.update(other, 9);
    emit(first.original.c_str(), 210, 160);
    if (result.primary != first.display) return __LINE__;
    result = {};
    other = std::make_shared<Frame>(*other);
    other->entries[99].display = "Different result";
    m.update(other, 9);
    emit(first.original.c_str(), 210, 160);
    if (result.passes) return __LINE__;
    other = std::make_shared<Frame>(*frame);
    other->entries[97].display.assign(300, 'x');
    other->entries[97].parts = {{0xffffff, std::wstring(300, L'x')}};
    m.update(other, 10);
    auto native = list->IdxBuffer.Size;
    emit(first.original.c_str(), 210, 160);
    if (result.passes || list->IdxBuffer[native] == list->IdxBuffer[native+1]) return __LINE__;
    other = std::make_shared<Frame>(*frame);
    other->flags = 0;
    m.update(other, 11);
    emit(first.original.c_str(), 210, 180);
    emit(second.original.c_str(), 210, 210);
    if (result.passes || !valid) return __LINE__;
    other = std::make_shared<Frame>(*frame);
    other->external = true;
    m.update(other, 12);
    emit(first.original.c_str(), 10, 180);
    emit(second.original.c_str(), 250, 180);
    if (result.passes) return __LINE__;
    emit(first.original.c_str(), 10, 200);
    if (result.primary != first.display) return __LINE__;
    result = {};
    list->PushClipRect({0,0}, {400,300}, false);
    emit(second.original.c_str(), 10, 230);
    list->PopClipRect();
    if (result.passes || !valid) return __LINE__;
    // Identical visible text can belong to distinct style documents.
    auto colored = std::make_shared<Frame>(*other);
    auto &copy = colored->entries[99] = first;
    copy.display = "Different result";
    copy.parts = {{0xffaa00, L"Different result"}};
    copy.source = {{0xffaa00, copy.original}};
    colored->entries[97].source = {{0xffffff, first.original}};
    m.update(colored, 13);
    emit(second.original.c_str(), 10, 200);
    result = {};
    emit(first.original.c_str(), 10, 220, 0xff00aaff);
    if (result.primary != copy.display) return __LINE__;
    result = {};
    emit(first.original.c_str(), 10, 240, 0xffff0000);
    if (result.passes) return __LINE__;
    emit(first.original.c_str(), 10, 260);
    if (result.primary != first.display || !valid) return __LINE__;
    result = {};
    measured = false;
    auto cached = std::make_shared<Frame>(*frame);
    auto &third = cached->entries[99];
    third.original = "A third message";
    third.display = "Three";
    third.parts = {{0xffffff, L"Three"}};
    m.update(cached, 20);
    emit(first.original.c_str(), 10, 230);
    emit(second.original.c_str(), 10, 250);
    emit(first.original.c_str(), 10, 270);
    if (result.passes) return __LINE__;
    emit(third.original.c_str(), 10, 290);
    if (result.primary != third.display || !valid) return __LINE__;
    // Clip rectangles supplied by the caller include editable text.
    // The safe path must forward them with no history lookup.
    result = {};
    output = &result;
    source = true;
    Clip fine{0,0,720,400};
    Paint p{font, {10,310}, px, 0xffffffff, 0, 0, reinterpret_cast<void *>(1)};
    m.paint(host, list, p, third.original.c_str(), nullptr, 0, &fine);
    output = nullptr;
    if (source || result.passes) return __LINE__;
    measured = true;
    m.update(frame, 30);
    list->PushClipRect({0, 68}, {700, 92}, false);
    outlined(first.original.c_str(), 101, 70, 0xffffffff);
    list->PopClipRect();
    if (result.passes) return __LINE__;
    list->PushClipRect({0, 92}, {700, 116}, false);
    outlined(second.original.c_str(), 101, 94, 0xffffffff);
    list->PopClipRect();
    if (!valid || result.primary != second.display) return __LINE__;
    auto blank = std::make_shared<Frame>();
    blank->mode = 1;
    blank->flags = 1;
    host.delivery = delivery;
    requests = 0;
    auto draw = [&](const char *s, float x, float y, unsigned role, unsigned color) {
        Paint p{font,{x,y},px,color,0,1,reinterpret_cast<void *>(uintptr_t(role))};
        m.paint(host,list,p,s,s+strlen(s),0,nullptr);
    };
    auto line = [&](const char *s, float y, bool outline) {
        float position[2]{104,y};
        Direct span{&host,position,s,unsigned(strlen(s)),0xffffffff};
        Scope scope(&span);
        if (outline) draw(s,104,y,4,0xff000000);
        draw(s,104,y,5,0xffffffff);
    };
    m.update(blank, 31);
    result = {};
    output = &result;
    // Cold start with no publisher and timestamps disabled. The two
    // passes must share an answer. An unowned copy stays untouched.
    line("Hello",120,true);
    line("Welcome",140,false);
    draw("Hello",104,160,5,0xffffffff);
    output = nullptr;
    if (requests != 2 || result.primary != "TranslatedTranslatedHello" || result.passes != 4)
        return __LINE__;
    result = {};
    output = &result;
    draw("[21:47:27]",20,120,5,0xffffffff);
    line("Hello",120,true);
    output = nullptr;
    if (requests != 3 || result.primary != "[21:47:27]Translated") return __LINE__;
    {
        const char *body = "Welcome";
        float pos[2]{104,140};
        Direct span{&host,pos,body,7,0xffffffff};
        Scope scope(&span);
        draw("Other",104,140,5,0xffffffff);
        draw(body,104,200,5,0xffffffff);
        Scope clear(nullptr);
        draw(body,104,140,5,0xffffffff);
    }
    auto disabled = std::make_shared<Frame>(*blank);
    disabled->flags = 0;
    m.update(disabled, 32);
    line("Hello",120,true);
    if (requests != 3) return __LINE__;
    return 0;
}
extern "C" int room_history_fixture() {
    auto previous = ImGui::GetCurrentContext();
    auto context = ImGui::CreateContext();
    ImGui::SetCurrentContext(context);
    auto &io = ImGui::GetIO();
    io.DisplaySize = {800, 600};
    io.IniFilename = io.LogFilename = nullptr;
    io.Fonts->AddFontDefault();
#if IMGUI_VERSION_NUM >= 19200
    io.BackendFlags |= ImGuiBackendFlags_RendererHasTextures;
#else
    io.Fonts->Build();
#endif
    ImGui::NewFrame();
    ImGui::Begin("History");
    int result = check();
    ImGui::GetWindowDrawList()->PopClipRect();
    ImGui::End();
    ImGui::Render();
    ImGui::DestroyContext(context);
    ImGui::SetCurrentContext(previous);
    return result;
}
} // namespace room::engine::fixture
