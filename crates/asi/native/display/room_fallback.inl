// Included inside room. Read the host's built atlas on the UI thread.
// Neither the font file nor the requested ranges prove glyph coverage.
namespace fallback {
struct Vector { int size, capacity; const unsigned *data; };
struct Face {
    Vector advances;
    float fallback, size;
    Vector lookup, glyphs;
};
static_assert(offsetof(Face, lookup) == 20 && offsetof(Face, glyphs) == 32);
const void *const *context = nullptr;
unsigned fontOffset = 0;

const Face *current() {
    __try {
        if (!context || !*context) return nullptr;
        auto p = static_cast<const unsigned char *>(*context) + fontOffset;
        return *reinterpret_cast<const Face *const *>(p);
    } __except (EXCEPTION_EXECUTE_HANDLER) { return nullptr; }
}

enum class Coverage { Unknown, Present, Missing };
Coverage check(const Face *font, unsigned c) {
    __try {
        if (!font) return Coverage::Unknown;
        auto &map = font->lookup;
        auto &glyphs = font->glyphs;
        if (!map.data || !glyphs.data || map.size < 128 || map.size > 0x110000 ||
            map.size != font->advances.size || map.size > map.capacity ||
            glyphs.size < 1 || glyphs.size > 0x110000 || glyphs.size > glyphs.capacity)
            return Coverage::Unknown;
        if (c >= unsigned(map.size) || map.data[c] == ~0u) return Coverage::Missing;
        auto index = map.data[c];
        // ImWchar32, ten 32-bit words per glyph. Reject a changed ABI.
        if (index >= unsigned(glyphs.size) || (glyphs.data[index * 10] >> 2) != c)
            return Coverage::Unknown;
        return Coverage::Present;
    } __except (EXCEPTION_EXECUTE_HANDLER) { return Coverage::Unknown; }
}

// Windows ICU is optional. Cache only the conversion, never font coverage.
struct Romanizer {
    using Open = void *(__cdecl *)(const wchar_t *, int, int, const wchar_t *, int, void *, int *);
    using Run = void (__cdecl *)(const void *, wchar_t *, int *, int, int, int *, int *);
    using Close = void (__cdecl *)(void *);
    HMODULE library = LoadLibraryExW(L"icu.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    Run run = nullptr;
    Close close = nullptr;
    void *handle = nullptr;
    struct Entry { std::wstring source, result; };
    std::array<Entry, 128> cache{};
    Romanizer() {
        if (!library) return;
        auto open = reinterpret_cast<Open>(GetProcAddress(library, "utrans_openU"));
        run = reinterpret_cast<Run>(GetProcAddress(library, "utrans_transUChars"));
        close = reinterpret_cast<Close>(GetProcAddress(library, "utrans_close"));
        int error = 0;
        if (open && run && close)
            handle = open(L"Any-Latin; Latin-ASCII", -1, 0, nullptr, 0, nullptr, &error);
    }
    ~Romanizer() {
        if (handle) close(handle);
    }
    const std::wstring &convert(const std::wstring &source) {
        auto &e = cache[std::hash<std::wstring>{}(source) % cache.size()];
        if (e.source == source) return e.result;
        e.source = source;
        e.result.clear();
        if (!handle || source.size() > 256) return e.result;
        wchar_t data[1024];
        int n = int(source.size()), limit = n, error = 0;
        std::copy(source.begin(), source.end(), data);
        run(handle, data, &n, 1024, 0, &limit, &error);
        if (error <= 0 && n > 0 && n < 1024)
            e.result.assign(data, n);
        return e.result;
    }
};

template<class Query>
void adapt(char *text, int capacity, Query query) {
    // Keep the normal, fully covered path allocation-free.
    const char *cursor = text;
    while (*cursor) {
        if (static_cast<unsigned char>(*cursor) < 128) { ++cursor; continue; }
        unsigned c = 0;
        int length = ImTextCharFromUtf8(&c, cursor, nullptr);
        if (!length) return;
        if (query(c) == Coverage::Missing || length == 4) break;
        cursor += length;
    }
    if (!*cursor) return;
    int bytes = int(strlen(text));
    int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, bytes, nullptr, 0);
    if (!n || n == bytes) return;
    std::wstring input(n, 0), output;
    if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, bytes, input.data(), n)) return;
    int start = 0;
    for (int i = 0; i < n;) {
        auto missing = [&](int pos) {
            unsigned c = input[pos];
            if (c < 128 || IS_LOW_SURROGATE(c)) return 0;
            int units = IS_HIGH_SURROGATE(c) ? 2 : 1;
            if (units == 2) {
                if (pos + 1 >= n) return 0;
                c = 0x10000 + ((c - 0xd800) << 10) + input[pos + 1] - 0xdc00;
            }
            WORD kind[2]{};
            return query(c) == Coverage::Missing &&
                GetStringTypeW(CT_CTYPE1, input.data() + pos, units, kind) &&
                (kind[0] & C1_ALPHA) ? units : 0;
        };
        int first = i;
        while (i < n) {
            int step = missing(i);
            if (!step) break;
            i += step;
        }
        if (first == i) { ++i; continue; }
        if (i - first > 256) continue;
        static thread_local Romanizer romanizer;
        auto &value = romanizer.convert(input.substr(first, i - first));
        if (value.empty() || !std::all_of(value.begin(), value.end(), [&](wchar_t c) {
            return (c == ' ' || c == '-' || c == '\'' || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z'))
                && query(c) == Coverage::Present;
        })) continue;
        output.append(input, start, first - start);
        output.append(value);
        start = i;
    }
    if (!start) return;
    output.append(input, start);
    auto required = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, output.c_str(), -1, nullptr, 0, nullptr, nullptr);
    if (required && required <= capacity)
        WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, output.c_str(), -1, text, capacity, nullptr, nullptr);
}

using Dynamic = bool (*)(char *, int);
std::atomic<Dynamic> dynamic{};

template<size_t N>
bool apply(char (&text)[N], const void *font = current()) {
    if (!font) {
        auto prepare = dynamic.load(std::memory_order_acquire);
        return !prepare || prepare(text, int(N));
    }
    auto face = static_cast<const Face *>(font);
    if (check(face, 'A') != Coverage::Present || check(face, 'a') != Coverage::Present) return true;
    adapt(text, int(N), [face](unsigned c) { return check(face, c); });
    return true;
}
}
