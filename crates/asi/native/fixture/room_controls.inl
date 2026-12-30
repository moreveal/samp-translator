namespace room::controls {
extern "C" bool room_controls_layout(HMODULE module, unsigned *offsets) {
    Layout layout{};
    if (!identify(module, layout)) return false;
    auto offset = [module](Code p) { return p ? uintptr_t(p) - uintptr_t(module) : 0u; };
    offsets[0] = offset(layout.measure);
    offsets[1] = offset(layout.add);
    offsets[2] = offset(layout.combo);
    offsets[3] = offset(layout.panelSize);
    offsets[4] = offset(layout.fieldSize);
    offsets[5] = offset(layout.tabSize);
    return true;
}

extern "C" int room_controls_fixture() {
    constexpr char title[] = "A label##hidden_id";
    constexpr char other[] = "Other label";
    unsigned char sites[5]{};
    Layout layout{};
    layout.plain = sites;
    layout.clipped = sites + 1;
    layout.panelDraw = sites + 2;
    layout.wrapped = sites + 4;
    auto data = reinterpret_cast<Code>(title);
    layout.literals[0] = {data, data + sizeof title};
    if (literal(layout, title, nullptr) != 7 || literal(layout, title, title+4) != 4 ||
        literal(layout, title+7, nullptr) || literal(layout, other, nullptr)) return __LINE__;
    Measurements measured;
    measured.start(title, 7, false);
    if (measured.take(layout, sites, title, title+7)) return __LINE__;
    for (auto call : {layout.plain, layout.clipped, layout.panelDraw, layout.wrapped}) {
        auto &slot = measured.start(title, 7, call == layout.panelDraw, call == layout.wrapped);
        slot.epoch = 1;
        if (measured.take(layout, call, other, other+7) ||
            measured.take(layout, sites+3, title, title+7) ||
            measured.take(layout, call, title, title+6) ||
            measured.take(layout, call, title, title+7) != &slot ||
            measured.take(layout, call, title, title+7)) return __LINE__;
    }
    measured.start(title, 7, true).epoch = 1;
    if (measured.take(layout, layout.clipped, title, title+7)) return __LINE__;
    measured.clear();
    if (measured.take(layout, layout.panelDraw, title, title+7)) return __LINE__;
    Tab room;
    layout.tabSize = sites+1;
    layout.tabDraw = sites+2;
    char dynamic[] = "Dynamic room";
    if (room.begin(layout, sites, sites, dynamic, nullptr) ||
        room.begin(layout, layout.tabSize, sites, dynamic, dynamic+3)) return __LINE__;
    auto label = room.begin(layout, layout.tabSize, sites, dynamic, nullptr);
    if (!label || label->length != strlen(dynamic)) return __LINE__;
    label->epoch = 1;
    if (room.begin(layout, sites+3, sites, "12", nullptr) ||
        room.take(layout, sites+4, sites, "12", nullptr) ||
        room.take(layout, layout.tabDraw, sites, dynamic, nullptr) != label ||
        room.take(layout, layout.tabDraw, sites, dynamic, nullptr)) return __LINE__;
    room.begin(layout, layout.tabSize, sites, dynamic, nullptr)->epoch = 1;
    if (room.take(layout, layout.tabDraw, sites+1, dynamic, nullptr)) return __LINE__;
    room.begin(layout, layout.tabSize, sites, dynamic, nullptr)->epoch = 1;
    dynamic[0] = 'X';
    if (room.take(layout, layout.tabDraw, sites, dynamic, nullptr)) return __LINE__;
    Options list{[](void *data, int index, const char **value) {
        if (index != 2) return false;
        *value = static_cast<const char *>(data);
        return true;
    }, const_cast<char *>(title)};
    const char *selected = nullptr;
    if (!option(&list, 2, &selected) || selected != title || list.value != title ||
        option(&list, 3, &selected) || list.value) return __LINE__;
    return 0;
}
} // namespace room::controls
