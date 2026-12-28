// CDXUTDialog::DrawText(text, element, bounds, shadow, count).
using PanelText = HRESULT(__thiscall *)(void *, const char *, void *, RECT *, int, int);
extern "C" {
PanelText dxut_original = nullptr;
}

namespace {
bool executable(void *address) {
    MEMORY_BASIC_INFORMATION info{};
    return VirtualQuery(address, &info, sizeof info) && info.State == MEM_COMMIT &&
           !(info.Protect & PAGE_GUARD) && (info.Protect & 0xf0);
}

// Packed DXUT arrays. Only inspect the element supplied by the renderer.
// Edit controls (including IME), scroll bars and sliders are excluded.
bool ownsElement(void *panel, void *element, void *list, bool *listCell = nullptr, void *edit = nullptr,
                 bool *button = nullptr) {
    auto controls = field<void **>(panel, 0x15e);
    int count = field<int>(panel, 0x162);
    if (!controls || count <= 0 || count > 128)
        return false;
    for (int i = 0; i < count; ++i) {
        auto control = controls[i];
        if (!control || control == edit || field<void *>(control, 0x18) != panel || field<int>(control, 0x1c) != i)
            continue;
        int type = field<int>(control, 0x30);
        if (!((type >= 0 && type <= 4) || (type == 8 && control == list)))
            continue;
        auto elements = field<void **>(control, 0x20);
        int size = field<int>(control, 0x24);
        if (!elements || size <= 0 || size > 16)
            continue;
        for (int j = 0; j < size; ++j)
            if (elements[j] == element) {
                if (listCell)
                    *listCell = type == 8;
                if (button)
                    *button = type == 1;
                return true;
            }
    }
    return false;
}

// The panel copies its caption to a temporary buffer before drawing.
bool captionOf(void *panel, void *element) {
    if (!panel || panel != activePanel || !base ||
        element != static_cast<unsigned char *>(panel) + 0x176)
        return false;
    auto owner = field<void *>(base, api.dialog);
    return owner && field<void *>(owner, 28) == panel && field<int>(owner, 40) &&
           field<unsigned char>(panel, 0x14);
}

// DXUT advances the left edge for each cell but passes the right edge
// of the entire list. Read the same relative stops before panel offsets.
int cellWidth(void *list, const RECT &rect) {
    const int count = field<int>(list, 0x4d);
    if (count < 0 || count > 3 || rect.right <= rect.left)
        return -1;
    if (!count)
        return 0;
    const auto area = field<RECT>(list, 0x10f);
    if (area.left < 0 || area.right > 65536 || area.left >= area.right ||
        rect.left < area.left || rect.right > area.right)
        return -1;
    LONG left = area.left;
    for (int i = 0; i < count; ++i) {
        int step = field<int>(list, 0x51 + 4 * i);
        if (step <= 0 || step > area.right - left)
            return -1;
        if (rect.left == left)
            return std::min<LONG>(rect.right - left, step);
        left += step;
    }
    return rect.left == left ? rect.right - left : -1;
}

void *panelFont(void *panel, void *element, bool caption, const RECT *rect, int &width, bool &inlineTabs, int &kind) {
    __try {
        auto owner = field<void *>(base, api.dialog);
        bool listCell = false, button = false;
        if (!owner || field<void *>(owner, 28) != panel || !field<int>(owner, 40) ||
            (!caption && !ownsElement(panel, element, field<void *>(owner, 32), &listCell,
                                      field<void *>(owner, 36), &button)))
            return nullptr;
        kind = caption ? 0x202 : button ? 0x302 : 0x102;
        if (listCell && (!rect || (width = cellWidth(field<void *>(owner, 32), *rect)) < 0))
            return nullptr;
        inlineTabs = listCell && width == 0 && field<int>(owner, 44) == 2;
        auto manager = field<void *>(panel, 0x13a);
        auto index = field<unsigned>(element, 4);
        if (!manager || index >= field<unsigned>(panel, 0x156))
            return nullptr;
        auto id = field<unsigned *>(panel, 0x152)[index];
        if (id >= field<unsigned>(manager, 0x18))
            return nullptr;
        auto node = field<void **>(manager, 0x14)[id];
        auto font = field<void *>(node, 0x104);
        auto table = field<void **>(font, 0);
        if (!executable(table[14]) || !executable(table[15]) || table[14] == table[15])
            return nullptr;
        return font;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return nullptr;
    }
}

// A shared font can also draw unrelated UI. Keep the continuation callable
// on every thread, but only translate the exact span inside this panel call.
struct Row {
    void *font;
    const char *source;
    int count;
    int width;
    bool inlineTabs;
    int kind;
};
thread_local Row *row = nullptr;
Narrow originalRow = nullptr;

int paintRow(void *font, void *batch, const char *output, unsigned n, RECT bounds, DWORD flags, DWORD color,
             bool inlineTabs = false) {
    // LIST supplies a whole row. TABLIST supplies a bounded cell at a native stop.
    if (!n || n > 8192 || (flags & DT_CALCRECT))
        return 0;
    const bool tabs = memchr(output, '\t', n) != nullptr;
    if (tabs && !inlineTabs)
        return 0;
    // R3 passes DT_EXPANDTABS even for an already separated TABLIST cell.
    // For a complete LIST row drawRuns measures all fields before painting.
    flags &= ~DT_EXPANDTABS;
    if (tabs || memchr(output, '{', n)) {
        if (flags & ~(DT_SINGLELINE | DT_CENTER | DT_RIGHT | DT_BOTTOM | DT_VCENTER | DT_NOCLIP))
            return 0;
        return drawRuns(font, nullptr, batch, output, int(n), bounds, flags, color, 0, nullptr, true);
    }
    wchar_t value[8192];
    int size = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, output, int(n), value, 8192);
    RECT measured = bounds;
    auto draw = wide(font);
    if (!size ||
        draw(font, nullptr, value, size, &measured, (flags & ~DT_NOCLIP) | DT_CALCRECT, color) <= 0 ||
        measured.right - measured.left > bounds.right - bounds.left ||
        measured.bottom - measured.top > bounds.bottom - bounds.top)
        return 0;
    return draw(font, batch, value, size, &bounds, flags, color);
}

int WINAPI drawRow(void *font, void *batch, const char *text, int count, RECT *rect, DWORD flags, DWORD color) {
    if (row && row->font == font && text == row->source && rect && !(flags & DT_CALCRECT) &&
        rect->right > rect->left && rect->bottom > rect->top && (count == -1 || (count > 0 && count <= 4096))) {
        // A caller can supply a substring without a terminating NUL. Never
        // read beyond the panel's span, including on a second shadow pass.
        if (row->count >= 0 && (count < 0 || count > row->count))
            return originalRow(font, batch, text, count, rect, flags, color);
        size_t length = count == -1 ? strnlen_s(text, 4097) : size_t(count);
        auto frame = current();
        char output[8192];
        unsigned n = frame && length && length <= 4096
            ? surface_text(frame->page, row->kind, text, unsigned(length), output, sizeof output, color) : 0;
        if (n) {
            RECT bounds = *rect;
            if (row->width > 0 && row->width < bounds.right - bounds.left)
                bounds.right = bounds.left + row->width;
            int result = paintRow(font, batch, output, n, bounds, flags, color, row->inlineTabs);
            if (result > 0)
                return result;
        }
    }
    return originalRow(font, batch, text, count, rect, flags, color);
}

extern "C" bool st_end_scene(void *, void *, void **);

bool observeRows(void *font) {
    // Bind once on the render thread. A replacement implementation keeps its
    // own renderer. Device resets can reuse the same method on a new object.
    auto method = field<void **>(font, 0)[14];
    static void *const target = st_end_scene(method, reinterpret_cast<void *>(drawRow),
                                             reinterpret_cast<void **>(&originalRow)) ? method : nullptr;
    return target == method;
}

HRESULT __fastcall panelText(void *panel, void *, const char *text, void *element, RECT *rect,
                             int shadow, int count) {
    // Nested font calls must never bypass the DXUT control ownership check.
    Scope guard(0);
    Row scope{nullptr, text, count, 0};
    auto previous = row;
    row = nullptr;
    if (panel && panel == activePanel && element && text && !previous && count >= -1) {
        auto font = panelFont(panel, element, captionOf(panel, element), rect, scope.width, scope.inlineTabs, scope.kind);
        if (font && observeRows(font)) {
            scope.font = font;
            row = &scope;
        }
    }
    if (!row && text && !previous && captionOf(panel, element)) {
        // Without a wide renderer only substitute a bounded local caption.
        auto frame = current();
        size_t length = count == -1 ? strnlen_s(text, 256) : size_t(count);
        char translated[256];
        unsigned n = frame && length && length < 256
            ? surface_text(frame->page, 2, text, unsigned(length), translated, sizeof translated, 0xffffffff)
            : 0;
        if (n && n < sizeof translated) {
            auto result = dxut_original(panel, translated, element, rect, shadow, -1);
            row = previous;
            return result;
        }
    }
    auto result = dxut_original(panel, text, element, rect, shadow, count);
    row = previous;
    return result;
}
} // namespace

extern "C" void *st_dxut() { return reinterpret_cast<void *>(&panelText); }

// DX9 fixture: packed control ownership and finite native row bounds.
static bool testPanelRow(void *font, void *batch) {
    unsigned char panel[0x170]{}, control[0x158]{}, element[16]{};
    void *controls[] = {control}, *elements[] = {element};
    auto put = [](unsigned char *where, int offset, auto value) {
        memcpy(where + offset, &value, sizeof value);
    };
    put(panel, 0x15e, controls);
    put(panel, 0x162, 1);
    put(control, 0x18, panel);
    put(control, 0x20, elements);
    put(control, 0x24, 1);
    put(control, 0x30, 8);
    bool listCell = false;
    if (!ownsElement(panel, element, control, &listCell) || !listCell || ownsElement(panel, element, nullptr) ||
        ownsElement(panel, panel, control))
        return false;
    put(control, 0x10f, RECT{16, 11, 426, 335});
    put(control, 0x4d, 1);
    put(control, 0x51, 276);
    const RECT first{16, 11, 426, 29}, second{292, 11, 426, 29};
    if (cellWidth(control, first) != 276 || cellWidth(control, second) != 134 ||
        cellWidth(control, {17, 11, 426, 29}) >= 0)
        return false;
    put(control, 0x51, 0);
    if (cellWidth(control, first) >= 0)
        return false;
    put(control, 0x4d, 0);
    if (cellWidth(control, first) != 0)
        return false;
    const char item[] = "{FFA000}Promo code";
    const char command[] = "{AAAAAA}[ /stats ]";
    // This general font fixture uses a larger font than the list capture.
    if (!paintRow(font, batch, item, sizeof item - 1, {16, 11, 292, 35}, DT_EXPANDTABS, 0xffffffff) ||
        !paintRow(font, batch, command, sizeof command - 1, {292, 11, 426, 35}, DT_EXPANDTABS, 0xffffffff) ||
        paintRow(font, batch, item, sizeof item - 1, {16, 11, 24, 29}, DT_EXPANDTABS, 0xffffffff) ||
        paintRow(font, batch, "a\tb", 3, first, DT_EXPANDTABS, 0xffffffff))
        return false;
    for (int type : {5, 6, 7, 9}) {
        put(control, 0x30, type);
        if (ownsElement(panel, element, control))
            return false;
    }
    put(control, 0x30, 1);
    if (!ownsElement(panel, element, nullptr) ||
        ownsElement(panel, element, nullptr, nullptr, control))
        return false;
    put(control, 0x18, control);
    if (ownsElement(panel, element, nullptr))
        return false;
    const char label[] = "Station";
    if (!base) {
        auto table = field<void **>(font, 0);
        auto method = table[14];
        RECT bounds{4, 4, 190, 32};
        // An unrelated draw on the same font goes straight to the trampoline.
        if (!observeRows(font) || !observeRows(font) || field<void **>(font, 0) != table ||
            table[14] != method || reinterpret_cast<Narrow>(method)(
                font, batch, label, -1, &bounds, DT_SINGLELINE, 0xffffffff) <= 0)
            return false;
    }
    const char mixed[] = "역 · Станция";
    return paintRow(font, batch, mixed, sizeof mixed - 1, {4, 4, 340, 48},
                    DT_SINGLELINE | DT_CENTER, 0xffffffff) > 0 &&
           !paintRow(font, batch, mixed, 1, {4, 4, 340, 48}, DT_SINGLELINE, 0xffffffff) &&
           !paintRow(font, batch, label, 7, {4, 4, 6, 32}, DT_SINGLELINE, 0xffffffff) &&
           paintRow(font, batch, label, 7, {4, 4, 190, 32}, DT_SINGLELINE, 0xffffffff) > 0;
}
