#pragma once
#include <cstddef>
// Order matches src/game/profiles.rs. Only a validated layout can publish these values.
struct ClientApi {
    size_t entry,draw,lost,labels,bubbles,dialogDraw,smallText,submit,read,confirm,cursor,
           setCursor,findCommand,addCommand,open,setWide,caret,focus;
    size_t chat,input,dialog,game;
};
inline ClientApi api{};
static_assert(sizeof(ClientApi)==22*sizeof(size_t));
