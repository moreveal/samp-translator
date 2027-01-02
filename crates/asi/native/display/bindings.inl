// Only CMessages can supply atlas bytes. This sidecar is scoped to one
// candidate and never goes through the model, UTF-8 cache or client memory.
struct KeyRun {
    unsigned char bytes[4096];
    bool used = false;
    bool append(const char *label, unsigned n, char *out, unsigned offset) {
        if (offset > sizeof bytes || n > sizeof bytes - offset) return false;
        for (unsigned i = 0; i < n; ++i) {
            const unsigned char c = label[i];
            if (c < 32) return false;
            if (c == '~') {
                // A controller sprite or a color remains a native control.
                if (i + 2 >= n || label[i+2] != '~') return false;
                memcpy(out + offset + i, label + i, 3);
                i += 2;
                continue;
            }
            if (!used) {
                memset(bytes, 0, sizeof bytes);
                used = true;
            }
            bytes[offset + i] = c;
            // Keep one LTR layout position per legacy byte. The sidecar
            // supplies both the actual ink and the pen advance.
            out[offset + i] = c < 127 ? char(c) : 'X';
        }
        return true;
    }
};

namespace {
unsigned fontSlot(unsigned char c, unsigned role) {
    unsigned i = c == '_' ? 0 : c - 32;
    if (role < 2) return i == 145 ? 64 : i > 155 ? 209 : i;
    if (role == 3) {
        switch (i) {
        case 1: return 208;
        case 4: return 93;
        case 7: return 206;
        case 8: case 9: return i + 86;
        case 14: return 207;
        case 26: return 154;
        }
    }
    if (i == 6) return 10;
    if (i >= 16 && i <= 25) return i + 128;
    if (i == 31) return 91;
    if (i >= 33 && i <= 58) return i + 122;
    if (i == 62) return 32;
    if (i >= 65 && i <= 90) return i + 90;
    if (i >= 96 && i <= 118) return i + 85;
    if (i >= 119 && i <= 140) return i + 62;
    if (i == 141 || i == 142) return 204;
    return i == 143 ? 205 : i;
}

struct FontSheet {
    IDirect3DTexture9 *texture;
    unsigned char widths[210];
};

template<typename T> bool readFontField(uintptr_t address, T &out) {
    SIZE_T n = 0;
    return address >= 65536 && ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<void *>(address),
                                                 &out, sizeof out, &n) && n == sizeof out;
}

// PC CFont::Sprite -> RwTexture -> RwRaster -> D3D9 raster extension.
// Borrow the texture only during this synchronous call on the drawing thread.
bool activeSheet(unsigned face, IDirect3DDevice9 *device, FontSheet &sheet, unsigned role, unsigned rows) {
    uintptr_t tx, raster, ext, table, entry;
    if (face > 1 || !readFontField(0xc71ad0 + 4*face, tx) || !readFontField(tx, raster) ||
        !readFontField(0xb4e9e0, ext) || ext < 52 || ext > 4096 || (ext & 3) ||
        raster > UINTPTR_MAX - ext || !readFontField(raster + ext, sheet.texture) ||
        !readFontField(reinterpret_cast<uintptr_t>(sheet.texture), table) ||
        !readFontField(table + 17*4, entry) || !entry ||
        !readFontField(0xc718b0 + 210*face, sheet.widths))
        return false;
    IDirect3DDevice9 *owner = nullptr;
    if (sheet.texture->GetType() != D3DRTYPE_TEXTURE) return false;
    // A client may wrap only the drawing device. The sheet supplies CPU
    // samples via LockRect, never a texture bound to the drawing device.
    if (SUCCEEDED(sheet.texture->GetDevice(&owner)) && owner) {
        if (owner != device) st_screen_probe(role, rows, -8);
        owner->Release();
    }
    return true;
}
} // namespace
