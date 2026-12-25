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
bool ownsElement(void *panel, void *element, void *list) {
    auto controls = field<void **>(panel, 0x15e);
    int count = field<int>(panel, 0x162);
    if (!controls || count <= 0 || count > 128)
        return false;
    for (int i = 0; i < count; ++i) {
        auto control = controls[i];
        if (!control || field<void *>(control, 0x18) != panel || field<int>(control, 0x1c) != i)
            continue;
        int type = field<int>(control, 0x30);
        if (!((type >= 0 && type <= 4) || (type == 8 && control == list)))
            continue;
        auto elements = field<void **>(control, 0x20);
        int size = field<int>(control, 0x24);
        if (!elements || size <= 0 || size > 16)
            continue;
        for (int j = 0; j < size; ++j)
            if (elements[j] == element)
                return true;
    }
    return false;
}

// The panel copies its caption to a temporary buffer before drawing.
bool captionOf(void *panel, void *element) {
    return panel && panel == activePanel &&
           element == static_cast<unsigned char *>(panel) + 0x176 &&
           field<unsigned char>(panel, 0x14);
}

void *panelFont(void *panel, void *element, bool caption) {
    __try {
        auto owner = field<void *>(base, api.dialog);
        if (!owner || field<void *>(owner, 28) != panel || !field<int>(owner, 40) ||
            field<int>(owner, 44) == 3 ||
            (!caption && !ownsElement(panel, element, field<void *>(owner, 32))))
            return nullptr;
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
};
thread_local Row *row = nullptr;
Narrow originalRow = nullptr;

int paintRow(void *font, void *batch, const char *output, unsigned n, RECT bounds, DWORD flags, DWORD color) {
    wchar_t value[8192];
    int size = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, output, int(n), value, 8192);
    RECT measured = bounds;
    auto draw = wide(font);
    if (!size || wmemchr(value, L'\t', size) || wmemchr(value, L'{', size) ||
        draw(font, nullptr, value, size, &measured, (flags & ~DT_NOCLIP) | DT_CALCRECT, color) <= 0 ||
        measured.right - measured.left > bounds.right - bounds.left ||
        measured.bottom - measured.top > bounds.bottom - bounds.top)
        return 0;
    return draw(font, batch, value, size, &bounds, flags, color);
}

int WINAPI drawRow(void *font, void *batch, const char *text, int count, RECT *rect, DWORD flags, DWORD color) {
    if (row && row->font == font && text == row->source && rect && !(flags & DT_CALCRECT) &&
        rect->right > rect->left && rect->bottom > rect->top && (count == -1 || (count > 0 && count <= 4096))) {
        size_t length = count == -1 ? strnlen_s(text, 4097) : size_t(count);
        auto frame = current();
        char output[8192];
        unsigned n = frame && length && length <= 4096
            ? surface_text(frame->page, 0x102, text, unsigned(length), output, sizeof output, color) : 0;
        if (n) {
            RECT bounds = *rect;
            int result = paintRow(font, batch, output, n, bounds, flags, color);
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
    Row scope{nullptr, text};
    auto previous = row;
    row = nullptr;
    if (text && !previous && captionOf(panel, element)) {
        // Let DXUT position both the caption and its shadow using the same string.
        auto frame = current();
        size_t length = strnlen_s(text, 256);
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
    if (panel && panel == activePanel && element && text && !previous) {
        auto font = panelFont(panel, element, captionOf(panel, element));
        if (font && observeRows(font)) {
            scope.font = font;
            row = &scope;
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
    unsigned char panel[0x170]{}, control[0x40]{}, element[16]{};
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
    if (!ownsElement(panel, element, control) || ownsElement(panel, element, nullptr) ||
        ownsElement(panel, panel, control))
        return false;
    put(control, 0x30, 6);
    if (ownsElement(panel, element, control))
        return false;
    put(control, 0x30, 1);
    if (!ownsElement(panel, element, nullptr))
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
    return !paintRow(font, batch, label, 7, {4, 4, 6, 32}, DT_SINGLELINE, 0xffffffff) &&
           paintRow(font, batch, label, 7, {4, 4, 190, 32}, DT_SINGLELINE, 0xffffffff) > 0;
}
