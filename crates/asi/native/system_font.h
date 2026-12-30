#pragma once
#include <windows.h>
#include <cstring>

// Each owner controls the lifetime of its read-only Windows font view.
// The replacement chat borrows it across resets, the UI only during Build.
namespace system_font {
struct Blob { const void *data; unsigned size; };
struct File {
    File() = default;
    File(const File &) = delete;
    File &operator=(const File &) = delete;
    Blob blob{};
    bool tried = false;
    const Blob *open(const wchar_t *name) {
        if (tried) return blob.data ? &blob : nullptr;
        tried = true;
        wchar_t path[MAX_PATH]{};
        auto n = GetWindowsDirectoryW(path, MAX_PATH);
        if (!n || n >= MAX_PATH || wcscat_s(path, L"\\Fonts\\") || wcscat_s(path, name))
            return nullptr;
        auto file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE,
                                nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (file == INVALID_HANDLE_VALUE) return nullptr;
        LARGE_INTEGER size{};
        auto valid = GetFileSizeEx(file, &size) && size.QuadPart >= 12 && size.QuadPart <= 48 * 1024 * 1024;
        auto mapping = valid ? CreateFileMappingW(file, nullptr, PAGE_READONLY, 0, 0, nullptr) : nullptr;
        CloseHandle(file);
        if (!mapping) return nullptr;
        auto view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        CloseHandle(mapping);
        if (!view) return nullptr;
        if (memcmp(view, "\0\x01\0\0", 4) && memcmp(view, "ttcf", 4)) {
            UnmapViewOfFile(view);
            return nullptr;
        }
        blob = {view, size.LowPart};
        return &blob;
    }
    ~File() { if (blob.data) UnmapViewOfFile(blob.data); }
};
}
