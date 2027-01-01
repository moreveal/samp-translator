// An ImGui engine is useful without a menu, private editor or font
// registration adapter. All bindings below are per copy of ImGui.
namespace room::engine {
struct Geometry {
    unsigned stride = 0, element = 0;
    bool valid() const {
        return element >= 28 && element < stride && stride <= 128 &&
               stride-element >= 12 && stride-element <= 64 && (stride | element) % 4 == 0;
    }
};
struct Layout {
    void *measure = nullptr, *addText = nullptr;
    bool extended = false;
    void *settings = nullptr, *preview = nullptr;
    void *push = nullptr;
    unsigned optional = 0;
    void *panel = nullptr, *io = nullptr;
    unsigned fontOffset = 0;
    void *add = nullptr, *remove = nullptr, *contains = nullptr;
    Geometry shape;
    void *emitter = nullptr;
    std::array<void *, 8> callers{};
};
extern "C" bool room_find_engine(const unsigned char *, unsigned, void **);
bool identify(HMODULE module, Layout &out) {
    bool conflict = false;
    if (!compat::forEachCode(module, [&](const unsigned char *start, unsigned length) {
        void *s[24]{};
        if (!room_find_engine(start, length, s)) return;
        if (out.measure) conflict = true;
        out = {s[0], s[1], s[2] != nullptr, s[3], s[4], s[5], uintptr_t(s[6]), s[7],
               s[8], uintptr_t(s[9]), s[10], s[11], s[12], {uintptr_t(s[13]), uintptr_t(s[14])}, s[15]};
        std::copy_n(s+16, out.callers.size(), out.callers.begin());
    })) return false;
    return out.measure && out.addText && !conflict;
}

using Measure = float *(__cdecl *)(float *, const char *, const char *, bool, float);
using Standard = void (__thiscall *)(void *, void *, float, const float *, unsigned, const char *,
                                    const char *, float, const void *);
using Extended = void (__thiscall *)(void *, void *, float, const float *, unsigned, const char *,
                                    const char *, float, const void *, unsigned, unsigned);
struct Position { float x, y; };
struct Clip { float x1, y1, x2, y2; };
struct Paint {
    void *font;
    Position pos;
    float px;
    unsigned color, first, second;
    const void *site;
};
using Delivery = unsigned (*)(uintptr_t, const char *, unsigned, char *, unsigned, unsigned);
using Emitter = void (__cdecl *)(const float *, unsigned, const char *, unsigned);
struct Host {
    Emitter emit = nullptr;
    std::array<void *, 8> callers{};
    Delivery delivery = nullptr;
    Measure measure = nullptr;
    Standard standard = nullptr;
    Extended extended = nullptr;
    bool labels = false, fonts = false;
    Geometry shape;
    std::atomic<bool> ready{};
    void paint(void *list, const Paint &p, const char *begin, const char *end,
               float wrap = 0, const void *clip = nullptr) const {
        if (extended)
            extended(list, p.font, p.px, &p.pos.x, p.color, begin, end, wrap, clip, p.first, p.second);
        else
            standard(list, p.font, p.px, &p.pos.x, p.color, begin, end, wrap, clip);
    }
};

// Read the public ImDrawList buffers. Validate their shape, the final
// command, index width and each glyph quad before changing any reference.
// Indices, vertices, command counts and texture ownership stay with ImGui.
struct Buffer {
    int count, capacity;
    void *data;
    bool valid() const {
        return count >= 0 && count <= capacity && capacity <= (1 << 24) && (!count || data);
    }
};
struct List { Buffer commands, indices, vertices; };
struct Mark {
    int indices, vertices, commands;
    unsigned base, start;
    Clip clip;
    bool same(const Mark &other) const {
        return indices == other.indices && vertices == other.vertices && commands == other.commands &&
               base == other.base && start == other.start && !memcmp(&clip, &other.clip, sizeof clip);
    }
};
static_assert(sizeof(List) == 36 && sizeof(ImDrawVert) == 20);
bool mark(const void *list, Geometry shape, Mark &out) {
    if (!shape.valid()) return false;
    __try {
        auto &b = *static_cast<const List *>(list);
        if (!b.commands.valid() || !b.indices.valid() || !b.vertices.valid() ||
            b.commands.count < 1 || b.commands.count > 65536) return false;
        auto cmd = static_cast<const unsigned char *>(b.commands.data) + (b.commands.count-1)*shape.stride;
        auto fields = reinterpret_cast<const unsigned *>(cmd + shape.element-8);
        unsigned base = fields[0], start = fields[1], count = fields[2];
        if (base > unsigned(b.vertices.count) || start > unsigned(b.indices.count) ||
            count != unsigned(b.indices.count)-start || fields[3] || count % 3) return false;
        out = {b.indices.count, b.vertices.count, b.commands.count, base, start};
        memcpy(&out.clip, cmd, sizeof out.clip);
        return out.clip.x2 > out.clip.x1 && out.clip.y2 > out.clip.y1;
    } __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}

bool glyphs(const void *list, const Mark &before, const Mark &after) {
    if (before.commands != after.commands || before.start != after.start || before.base != after.base ||
        memcmp(&before.clip, &after.clip, sizeof before.clip) ||
        before.indices > after.indices || before.vertices > after.vertices ||
        (after.vertices-before.vertices) % 4 ||
        (after.vertices-before.vertices)/4*6 != after.indices-before.indices ||
        after.vertices-before.vertices > 32768 || unsigned(after.vertices)-after.base >= 65536)
        return false;
    __try {
        auto &b = *static_cast<const List *>(list);
        auto p = static_cast<const unsigned short *>(b.indices.data);
        auto v = unsigned(before.vertices)-before.base;
        for (auto i = before.indices; i < after.indices; i += 6, v += 4) {
            if (p[i] != v || p[i+1] != v+1 || p[i+2] != v+2 ||
                p[i+3] != v || p[i+4] != v+2 || p[i+5] != v+3) return false;
        }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}

struct Sample {
    const char *begin = nullptr, *end = nullptr;
    float width = 0, height = 0;
};
struct Line {
    Paint primary{};
    std::array<Paint, 12> shadows{};
    unsigned count = 0;
    float right = 0, height = 0;
};
struct Chunk { unsigned line, begin, end, color; float dx; };
constexpr unsigned rgb(unsigned c) {
    return (c >> 16 & 255) | (c & 0xff00) | ((c & 255) << 16);
}
constexpr unsigned maxLines = 12;

// The document already carries model-aligned styles. Reflow may split a
// run across lines but may never move a style from one word to another.
struct Document {
    std::string text;
    struct Run { unsigned end, color; };
    std::vector<Run> runs;

    bool load(const Item &item, bool fonts, bool joined, unsigned foreground) {
        if (item.display.empty() || item.display.size() > 8192 ||
            item.display == item.original || item.parts.empty()) return false;
        text.clear();
        runs.clear();
        if (joined) {
            if (item.joined.size() <= item.original.size()) return false;
            text.assign(item.joined, 0, item.joined.size()-item.original.size());
            runs.push_back({unsigned(text.size()), rgb(foreground)});
        }
        for (const auto &part : item.parts) {
            int n = int(part.text.size());
            if (!n || n > 8192 || runs.size() >= 128) return false;
            char bytes[8193];
            auto count = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, part.text.data(), n,
                                             bytes, 8192, nullptr, nullptr);
            if (!count) return false;
            bytes[count] = 0;
            if (fonts && !fallback::apply(bytes)) return false;
            text.append(bytes);
            if (text.size() > 8192) return false;
            runs.push_back({unsigned(text.size()), part.color & 0xffffff});
        }
        return !text.empty() && text.find_first_of("\r\n") == std::string::npos;
    }
};

float extent(Measure measure, const char *text, const char *end, float *height = nullptr) {
    float size[2]{};
    measure(size, text, end, false, -1.f);
    if (height) *height = size[1];
    return size[0] >= 0 && size[0] <= 131072 ? size[0] : -1;
}

struct Plan {
    Document doc;
    std::vector<Chunk> chunks;
    float widths[maxLines]{};

    bool arrange(Measure measure, const Line *lines, unsigned count, const Clip &clip) {
        chunks.clear();
        std::fill_n(widths, maxLines, 0.f);
        unsigned start = 0, run = 0;
        auto s = doc.text.data();
        for (unsigned line = 0; line < count && start < doc.text.size(); ++line) {
            const auto &native = lines[line];
            float available = clip.x2 - native.primary.pos.x;
            if (available < 1 || available > 65536) return false;
            // Keep the host's line starts. Prefer the observed span on
            // wrapped lines. The last line can use the remaining clip.
            float bound = available;
            if (line + 1 < count)
                bound = std::min(bound, std::max(native.right - native.primary.pos.x, native.primary.px));
            float consumed = 0;
            while (run < doc.runs.size()) {
                auto style = doc.runs[run];
                unsigned end = style.end;
                float width = extent(measure, s+start, s+end);
                if (width < 0) return false;
                if (consumed + width > bound) {
                    if (line + 1 == count) return false;
                    // Search legal UTF-8 boundaries. Prefer a word boundary
                    // but do not discard whitespace or split a code point.
                    unsigned lo = start, hi = end;
                    while (lo+1 < hi) {
                        auto mid = (lo+hi)/2;
                        while (mid > lo && (s[mid] & 0xc0) == 0x80) --mid;
                        if (mid == lo) break;
                        auto w = extent(measure, s+start, s+mid);
                        if (w >= 0 && consumed+w <= bound) lo = mid;
                        else hi = mid;
                    }
                    if (lo == start) break;
                    end = lo;
                    for (auto i = end; i > start; --i) {
                        if (s[i-1] == ' ') { end = i; break; }
                    }
                    width = extent(measure, s+start, s+end);
                    if (width < 0 || consumed + width > available) return false;
                }
                chunks.push_back({line, start, end, style.color, consumed});
                consumed += width;
                start = end;
                if (end < style.end) break;
                ++run;
            }
            widths[line] = consumed;
        }
        return start == doc.text.size() && !chunks.empty();
    }
};

// Retire only complete, verified glyph quads before GPU submission.
// Do not change any vector, write pointer, command offset or texture.
// Every retired triangle has zero area. Its vertices stay available to
// client-side selection and geometry queries.
bool retire(void *list, int first, int end) {
    auto &b = *static_cast<List *>(list);
    if (!b.indices.valid() || first < 0 || first >= end || end > b.indices.count ||
        (end-first)%3 || end-first > 196608) return false;
    auto indices = static_cast<unsigned short *>(b.indices.data);
    for (auto i = first; i < end; i += 3) indices[i+1] = indices[i];
    return true;
}

enum class Stage : unsigned {
    Observed, Translated, NoHistory, HasHistory, Candidate, Complete, MultipleRuns, Wrapped,
    Ambiguous, UnsupportedMesh, RejectedMesh, RejectedLayout, Overflow, EmitterReady, CountedDraw, Delivery,
    DirectDraw
};
extern "C" void room_flow_event(unsigned);
void record(Stage stage) {
    // At most one atomic publication per stage on each rendering thread.
    thread_local unsigned reported = 0;
    unsigned n = unsigned(stage), bit = 1u << n;
    if (!(reported & bit)) {
        reported |= bit;
        room_flow_event(n);
    }
}

#include "imgui_delivery.inl"
extern "C" void room_original(const char *, unsigned, unsigned);
extern "C" void room_span(const char *text, unsigned length, unsigned color) {
    roomHover.item.original.append(text, length);
    roomHover.item.source.emplace_back(color, std::string(text, length));
}

struct Batch {
    void *list = nullptr;
    Mark first{}, last{};
    unsigned offset = 0, pending = 0, length = 0, lineCount = 0, fragments = 0;
    bool measured = false;
    std::array<Paint, 12> shadows;
    std::array<Line, maxLines> lines;
    // Visible document, tagged document or an explicitly prefixed body.
    std::array<unsigned char, 100> candidates;
    enum Style : unsigned char { Exact, Different, Unknown };
    std::array<Style, 100> styles;

    void start(void *owner, const Mark &before) {
        list = owner;
        first = last = before;
        offset = pending = length = lineCount = fragments = 0;
        measured = false;
        candidates.fill(7);
        styles.fill(Exact);
    }

    bool match(const Frame &frame, const char *s, unsigned n, float y) {
        if (pending && n != length) return false;
        length = n;
        bool found = false, conflict = false;
        unsigned next = offset;
        const bool wrapped = lineCount && !pending &&
            y - lines[lineCount-1].primary.pos.y >= lines[lineCount-1].height * .5f;
        auto accepts = [&](const std::string &key) {
            // ImGui may consume spaces at a soft line break. Only skip
            // spaces present in the source at a confirmed new baseline.
            auto start = offset;
            if (wrapped && *s != ' ')
                while (start < key.size() && key[start] == ' ') ++start;
            if (key.size() < start+n || memcmp(key.data()+start, s, n)) return false;
            if (found && next != start) conflict = true;
            found = true;
            next = start;
            return true;
        };
        for (unsigned i = 0; i < candidates.size(); ++i) {
            auto &bits = candidates[i];
            if (!bits) continue;
            const auto &item = frame.entries[i];
            if ((bits & 1) && !accepts(item.original)) bits &= ~1;
            if ((bits & 2) && !accepts(item.tagged)) bits &= ~2;
            if ((bits & 4) && (item.joined.empty() ||
                (!offset && n <= item.joined.size()-item.original.size()) ||
                !accepts(item.joined))) bits &= ~4;
        }
        if (conflict || !found) return false;
        offset = next;
        return true;
    }

    // A native foreground can disambiguate otherwise identical rows
    // only when the complete color information exists for every candidate.
    void observeStyle(const Frame &frame, unsigned color) {
        for (unsigned i = 0; i < candidates.size(); ++i) {
            if (!candidates[i] || styles[i] != Exact) continue;
            const auto &item = frame.entries[i];
            if (!(candidates[i] & 1) || item.source.empty()) {
                styles[i] = Unknown;
                continue;
            }
            unsigned start = 0;
            for (const auto &span : item.source) {
                unsigned end = start + unsigned(span.second.size());
                if (end > offset && (span.first & 0xffffff) != rgb(color)) styles[i] = Different;
                start = end;
                if (start >= offset + length) break;
            }
            if (start < offset + length) styles[i] = Unknown;
        }
    }

    // Repeated deliveries are interchangeable for painting only when
    // their visible result, styles and original-on-hover are identical.
    static bool equivalent(const Item &a, const Item &b) {
        if (a.original != b.original || a.display != b.display || a.source != b.source ||
            a.parts.size() != b.parts.size()) return false;
        for (size_t i = 0; i < a.parts.size(); ++i)
            if (a.parts[i].color != b.parts[i].color || a.parts[i].text != b.parts[i].text)
                return false;
        return true;
    }

    int complete(const Frame &frame) const {
        int result = -1, styled = -1;
        bool incomplete = false;
        for (unsigned i = 0; i < candidates.size(); ++i) {
            if (!candidates[i]) continue;
            const auto &item = frame.entries[i];
            if (((candidates[i] & 1) && item.original.size() != offset) ||
                ((candidates[i] & 2) && item.tagged.size() != offset) ||
                ((candidates[i] & 4) && item.joined.size() != offset)) return -1;
            if ((candidates[i] & 4) && (candidates[i] & 3)) return -2;
            if (result == -1) result = int(i);
            else if (result >= 0 && ((candidates[result] & 4) != (candidates[i] & 4) ||
                     !equivalent(frame.entries[result], item))) result = -2;
            incomplete |= styles[i] == Unknown;
            if (styles[i] == Exact) styled = styled == -1 ? int(i) : -2;
        }
        if (result == -2 && !incomplete && styled >= 0) return styled;
        return result;
    }

    bool append(const Paint &p, float width, float height, bool paired) {
        if (!(width >= 0 && height >= 1 && height <= 256) || ++fragments > 128) return false;
        for (unsigned i = 0; i < pending; ++i) {
            if (fabsf(shadows[i].pos.x-p.pos.x) > 8 || fabsf(shadows[i].pos.y-p.pos.y) > 8)
                return false;
        }
        auto prev = lineCount ? &lines[lineCount-1] : nullptr;
        if (!prev || fabsf(prev->primary.pos.y - p.pos.y) > 1) {
            if (lineCount == maxLines || (prev && (p.pos.y-prev->primary.pos.y < height*.5f ||
                p.pos.y - prev->primary.pos.y > 3*height || prev->primary.font != p.font ||
                prev->primary.px != p.px || prev->primary.site != p.site))) return false;
            auto &line = lines[lineCount++];
            line.primary = p;
            line.count = pending;
            std::copy_n(shadows.begin(), pending, line.shadows.begin());
            line.height = height;
        } else {
            if (prev->primary.font != p.font || prev->primary.px != p.px ||
                prev->primary.site != p.site || prev->count != pending ||
                fabsf(prev->right-p.pos.x) > std::max(5.f, height*0.35f)) return false;
            for (unsigned i = 0; i < pending; ++i)
                if (prev->shadows[i].font != shadows[i].font ||
                    fabsf((prev->shadows[i].pos.x-prev->primary.pos.x)-(shadows[i].pos.x-p.pos.x)) > 1 ||
                    fabsf((prev->shadows[i].pos.y-prev->primary.pos.y)-(shadows[i].pos.y-p.pos.y)) > 1)
                    return false;
        }
        lines[lineCount-1].right = p.pos.x + width;
        measured |= paired;
        offset += length;
        pending = 0;
        return true;
    }

    bool paint(const Host &host, const Plan &plan) const {
        if (first.indices == last.indices || !glyphs(list, first, last)) return false;
        unsigned limit = 0;
        for (auto &chunk : plan.chunks) {
            limit += (chunk.end-chunk.begin) * 4 * (1+lines[chunk.line].count);
        }
        // Keep this small transaction within the same 16-bit vertex window.
        if (limit > 32768 || unsigned(last.vertices)-last.base+limit >= 65536) return false;
        auto data = plan.doc.text.data();
        auto emit = [&](const Chunk &chunk, Paint p) {
            p.pos.x += chunk.dx;
            host.paint(list, p, data+chunk.begin, data+chunk.end);
        };
        // Finish the outline before the foreground. An offset on the
        // next run must not cover the edge of the preceding glyph.
        for (auto &chunk : plan.chunks) {
            auto &line = lines[chunk.line];
            for (unsigned j = 0; j < line.count; ++j) emit(chunk, line.shadows[j]);
        }
        for (auto &chunk : plan.chunks) {
            auto primary = lines[chunk.line].primary;
            primary.color = (primary.color & 0xff000000) | rgb(chunk.color);
            emit(chunk, primary);
        }
        Mark end{};
        if (!mark(list, host.shape, end) || !glyphs(list, last, end) ||
            end.indices <= last.indices) {
            // A texture growth or command split can invalidate this attempt.
            retire(list, last.indices, static_cast<List *>(list)->indices.count);
            return false;
        }
        return retire(list, first.indices, last.indices);
    }
};

// A single matching label is insufficient evidence of log ownership.
// Confirm different complete deliveries through the same list and text
// path. Keep evidence local to this engine and expire it on idle frames.
struct Owner {
    void *list = nullptr;
    const void *site = nullptr;
    unsigned seen = 0, confirmed = 0;
    int slot = -1, prior = -1;
    bool paired = false;
    float y = 0, height = 0;
    Clip clip{};
};

struct Matcher {
    Batch batch;
    Plan plan;
    Snapshot frame;
    std::array<Owner, 8> owners{};
    std::array<Sample, 12> samples{};
    unsigned next = 0, tick = 0;
    bool busy = false, history = false;
    bool starts[256]{};

    bool accepts(const char *text) const {
        record(history ? Stage::HasHistory : Stage::NoHistory);
        return history && (batch.list || starts[static_cast<unsigned char>(*text)]);
    }

    void update(Snapshot snapshot, unsigned now) {
        if (!frame || !snapshot || (frame->profile != snapshot->profile ||
            frame->page != snapshot->page || frame->mode != snapshot->mode ||
            frame->external != snapshot->external || !snapshot->mode || !(snapshot->flags & 1) ||
            (snapshot->flags & 16))) {
            owners = {};
        }
        if (snapshot != frame) {
            history = false;
            std::fill_n(starts, 256, false);
            if (snapshot) for (auto &item : snapshot->entries) {
                if (item.original.empty()) continue;
                history = true;
                starts[static_cast<unsigned char>(item.original.front())] = true;
                if (!item.tagged.empty()) starts[static_cast<unsigned char>(item.tagged.front())] = true;
                if (!item.joined.empty()) starts[static_cast<unsigned char>(item.joined.front())] = true;
            }
            if (!history) owners = {};
        }
        frame = std::move(snapshot);
        tick = now;
        batch.list = nullptr;
        samples = {};
    }

    bool enabled() const {
        return !busy && frame && frame->mode && (frame->flags & 17) == 1;
    }

    void size(const char *begin, const char *end, const float *out) {
        if (enabled() && begin && out)
            samples[next++ % samples.size()] = {begin, end, out[0], out[1]};
    }

    bool owns(int slot) {
        if (batch.first.indices == batch.last.indices) return false;
        auto &line = batch.lines[0];
        auto choice = &owners.front();
        for (auto &test : owners) {
            if (test.list == batch.list && test.site == line.primary.site) {
                choice = &test;
                break;
            }
            if (!test.list || tick-test.seen > tick-choice->seen) choice = &test;
        }
        auto &owner = *choice;
        if (owner.list != batch.list || owner.site != line.primary.site || tick-owner.seen > 3 ||
            owner.clip.x1 != batch.first.clip.x1 || owner.clip.x2 != batch.first.clip.x2) {
            owner = {batch.list, line.primary.site};
            owner.clip = batch.first.clip;
        }
        // A scrolling list can push a different vertical clip for each
        // row. Only the horizontal viewport is shared between deliveries.
        // Within a single delivery every command must still match exactly.
        // Adjacent labels on one baseline are not distinct log lines.
        float distance = fabsf(owner.y - line.primary.pos.y);
        bool different = owner.slot >= 0 && owner.slot != slot && owner.seen == tick &&
            distance >= std::min(owner.height, line.height)*0.5f;
        // A host can cache widths before we see its first draw. In that
        // case require a third distinct full document on the same path.
        if (different && (owner.paired || batch.measured || line.count ||
            (owner.prior >= 0 && owner.prior != slot) ||
            (owner.confirmed && tick-owner.confirmed <= 2)))
            owner.confirmed = tick;
        owner.prior = different ? owner.slot : -1;
        owner.slot = slot;
        owner.y = line.primary.pos.y;
        owner.height = line.height;
        owner.seen = tick;
        owner.paired = batch.measured || line.count;
        return owner.confirmed && tick-owner.confirmed <= 2;
    }

    void hover(const Item &item) const {
        auto window = GetForegroundWindow();
        DWORD pid = 0;
        GetWindowThreadProcessId(window, &pid);
        POINT point{};
        if (pid != GetCurrentProcessId() || !GetCursorPos(&point) || !ScreenToClient(window, &point)) return;
        for (unsigned i = 0; i < batch.lineCount; ++i) {
            auto &line = batch.lines[i];
            auto p = line.primary.pos;
            RECT bounds{LONG(p.x), LONG(p.y), LONG(p.x+plan.widths[i]), LONG(p.y+line.height)};
            if (PtInRect(&bounds, point)) {
                roomHover = {bounds, item};
                return;
            }
        }
    }

    void directHover(const Host &host, const Paint &p, const char *text, unsigned n, const Direct &direct) const {
        POINT point{};
        DWORD pid = 0;
        auto window = GetForegroundWindow();
        GetWindowThreadProcessId(window, &pid);
        if (pid != GetCurrentProcessId() || !GetCursorPos(&point) || !ScreenToClient(window,&point) ||
            point.y < p.pos.y || point.x < p.pos.x || point.y > p.pos.y + 256) return;
        float height = 0;
        auto width = extent(host.measure, direct.answer, direct.answer+direct.answerLength, &height);
        RECT bounds{LONG(p.pos.x), LONG(p.pos.y), LONG(p.pos.x+width), LONG(p.pos.y+height)};
        if (PtInRect(&bounds, point)) {
            roomHover = {};
            roomHover.bounds = bounds;
            room_original(text, n, rgb(p.color));
        }
    }

    void paint(const Host &host, void *list, const Paint &p, const char *text,
               const char *end, float wrap, const void *clip) {
        if (enabled() && !clip && wrap <= 0 && list && text && text != end && (p.color >> 24) &&
            p.pos.x > -65536 && p.pos.x < 65536 && p.pos.y > -65536 && p.pos.y < 65536 &&
            p.px >= 0 && p.px <= 256 && (accepts(text) || (activeSpan && host.delivery))) {
            auto n = end ? uintptr_t(end) - uintptr_t(text) : strnlen_s(text, 4097);
            if (activeSpan && host.delivery && activeSpan->matches(host,p,text,end)) {
                record(Stage::CountedDraw);
                // Keep using the SA-MP document when the publisher has
                // a matching body. A replacement can divert just a subset.
                auto known = [&](const Item &item) {
                    auto same = [&](const std::string &key) {
                        return key.size() == n && !memcmp(key.data(), text, n);
                    };
                    return same(item.original) || same(item.tagged) || same(item.joined);
                };
                if (!history || std::none_of(frame->entries.begin(), frame->entries.end(), known)) {
                    batch.list = nullptr;
                    auto &scope = *activeSpan;
                    if (auto result = scope.present()) {
                        host.paint(list,p,result,result+scope.answerLength,wrap,clip);
                        if (p.color & 0xffffff) {
                            record(Stage::DirectDraw);
                            chat_event(1u << 28);
                            directHover(host,p,text,unsigned(n),scope);
                        }
                        return;
                    }
                    return host.paint(list,p,text,end,wrap,clip);
                }
            }
            if (history && n && n <= 4096) {
                Mark before{}, after{};
                bool measured = mark(list, host.shape, before);
                host.paint(list, p, text, end, wrap, clip);
                if (measured && mark(list, host.shape, after)) {
                    draw(host, list, p, text, unsigned(n), before, after);
                    return;
                }
                record(Stage::RejectedMesh);
                batch.list = nullptr;
                return;
            }
        }
        batch.list = nullptr;
        host.paint(list, p, text, end, wrap, clip);
    }

    void draw(const Host &host, void *list, const Paint &p, const char *text, unsigned n,
              const Mark &before, const Mark &after) {
        if (!enabled()) { batch.list = nullptr; return; }
        if (batch.list != list || !batch.last.same(before)) batch.start(list, before);
        if (!batch.match(*frame, text, n, p.pos.y)) {
            if (!batch.offset && !batch.pending) { batch.list = nullptr; return; }
            batch.start(list, before);
            if (!batch.match(*frame, text, n, p.pos.y)) { batch.list = nullptr; return; }
        }
        record(Stage::Candidate);
        if (!glyphs(list, before, after)) {
            record(Stage::RejectedMesh);
            batch.list = nullptr;
            return;
        }
        batch.last = after;
        if (!(p.color & 0xffffff)) {
            if (batch.pending == batch.shadows.size()) { batch.list = nullptr; return; }
            batch.shadows[batch.pending++] = p;
            return;
        }
        busy = true;
        float height = 0;
        auto width = extent(host.measure, text, text+n, &height);
        bool paired = false;
        for (auto &s : samples) {
            if (s.begin == text && (!s.end || s.end == text+n) && s.width == width && s.height == height) {
                paired = true;
                s = {};
            }
        }
        batch.observeStyle(*frame, p.color);
        if (batch.append(p, width, height, paired)) {
            auto slot = batch.complete(*frame);
            if (slot == -1) { busy = false; return; }
            if (slot < 0) record(Stage::Ambiguous);
            else record(Stage::Complete);
            if (slot >= 0 && owns(slot)) {
                const auto &item = frame->entries[slot];
                record(Stage::Observed);
                if (batch.fragments > 1) record(Stage::MultipleRuns);
                if (batch.lineCount > 1) record(Stage::Wrapped);
                chat_event(1u << 27);
                if (frame->external) chat_event(1u << 25);
                if (plan.doc.load(item, host.fonts, batch.candidates[slot] == 4,
                                  batch.lines[0].primary.color)) {
                    if (!plan.arrange(host.measure, batch.lines.data(), batch.lineCount, after.clip)) {
                        record(Stage::Overflow);
                    } else if (!batch.paint(host, plan)) {
                        record(Stage::RejectedMesh);
                    } else {
                        hover(item);
                        record(Stage::Translated);
                        chat_event(1u << 28);
                    }
                }
            }
        } else {
            record(Stage::RejectedLayout);
        }
        batch.list = nullptr;
        busy = false;
    }
};
} // namespace room::engine
