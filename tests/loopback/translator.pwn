#include <open.mp>
#include "samples.inc"

// Loopback fixture only. Never log input text or dialog contents.
main() {}
new Menu:shop, Text:banner, PlayerText:personal[MAX_PLAYERS];
new Text3D:replaceable, Text3D:clockLabel, seconds = 60;

forward updateClock();
public updateClock()
{
    seconds = (seconds + 59) % 60;
    Update3DTextLabelText(clockLabel, -1, "{FFAA00}До старта 00:%02d", seconds);
    return 1;
}

public OnGameModeInit()
{
    AddPlayerClass(0, 1481.0, -1740.0, 13.55, 0.0);
    shop = CreateMenu("Market", 2, 20.0, 140.0, 160.0, 100.0);
    SetMenuColumnHeader(shop, 0, "Item");
    SetMenuColumnHeader(shop, 1, "Price");
    for (new i; i < 12; i++)
    {
        AddMenuItem(shop, 0, "Item %d", i);
        if (i == 3) AddMenuItem(shop, 1, "");
        else AddMenuItem(shop, 1, "%d$", i + 99);
    }
    DisableMenuRow(shop, 2);
    banner = TextDrawCreate(80.0, 70.0, "Press ~k~~PED_SPRINT~ to run");
    TextDrawFont(banner, TEXT_DRAW_FONT:1);
    TextDrawTextSize(banner, 540.0, 20.0);
    TextDrawSetSelectable(banner, true);
    replaceable = Create3DTextLabel("Касса", -1, 1483.0, -1737.0, 14.0, 40.0, 0);
    clockLabel = Create3DTextLabel("01:00", -1, 1481.0, -1737.0, 14.0, 40.0, 0);
    for (new i; i < 48; i++)
    {
        Create3DTextLabel(samples[i], -1, 1460.0 + 2.0 * (i % 12),
            -1756.0 + 8.0 * (i / 12), 14.0, 40.0, 0, false);
    }
    SetTimer("updateClock", 1000, true);
    print("Translator fixture ready");
    return 1;
}

// Only count opt-in test traffic. Never print or retain message contents.
new roomReceipts[MAX_PLAYERS];

public OnPlayerText(playerid, text[])
{
    if (roomReceipts[playerid] > 0)
    {
        new kind[24] = "other";
        if (!strcmp(text, "Where is the airport?")) kind = "original";
        else if (!strcmp(text, "А где же аэропорт?")) kind = "fixture model result";
        else if (!strcmp(text, "Где аэропорт 42?")) kind = "edited";
        printf("Room receipt %d player %d kind %s bytes %d", roomReceipts[playerid]++, playerid, kind, strlen(text));
    }
    return 1;
}

public OnPlayerConnect(playerid)
{
    roomReceipts[playerid] = 0;
    personal[playerid] = CreatePlayerTextDraw(playerid, 80.0, 110.0, "SCORE");
    PlayerTextDrawTextSize(playerid, personal[playerid], 350.0, 20.0);
    PlayerTextDrawSetSelectable(playerid, personal[playerid], true);
    return 1;
}

public OnPlayerSpawn(playerid)
{
    SendClientMessage(playerid, -1, "Я {FF0000}не{FFFFFF} согласен");
    SendClientMessage(playerid, -1, "/d0 .. /d5, /menu, /draw, /change, /hide, /game, /burst, /say, /reuse, /room");
    return 1;
}

public OnPlayerCommandText(playerid, cmdtext[])
{
    if (strlen(cmdtext) == 3 && cmdtext[1] == 'd' && '0' <= cmdtext[2] <= '5')
    {
        new style = cmdtext[2] - '0';
        if (style == 3)
            ShowPlayerDialog(playerid, 3, DIALOG_STYLE_PASSWORD, "Password", "Leave this field empty.", "OK", "Back");
        else
            ShowPlayerDialog(playerid, style, DIALOG_STYLE:style, "Магазин",
                "Товар\tОписание\tЦена\n{FFAA00}Яблоко\t\t99$\nЧай\tГорячий\t100$", "Выбрать", "Назад");
    }
    else if (!strcmp(cmdtext, "/menu")) ShowMenuForPlayer(shop, playerid);
    else if (!strcmp(cmdtext, "/draw"))
    {
        TextDrawShowForPlayer(playerid, banner);
        PlayerTextDrawShow(playerid, personal[playerid]);
        SelectTextDraw(playerid, 0xFFAA00FF);
    }
    else if (!strcmp(cmdtext, "/change"))
    {
        TextDrawSetString(banner, "~r~TAXI~w~~n~GTA SA");
        PlayerTextDrawSetString(playerid, personal[playerid], "OK");
    }
    else if (!strcmp(cmdtext, "/hide"))
    {
        TextDrawHideForPlayer(playerid, banner);
        PlayerTextDrawHide(playerid, personal[playerid]);
        CancelSelectTextDraw(playerid);
    }
    else if (!strcmp(cmdtext, "/reuse"))
    {
        new old = _:replaceable;
        Delete3DTextLabel(replaceable);
        replaceable = Create3DTextLabel("Аптека", -1, 1483.0, -1737.0, 14.0, 40.0, 0);
        printf("Label replacement %d -> %d", old, _:replaceable);
    }
    else if (!strcmp(cmdtext, "/game")) GameTextForPlayer(playerid, "~r~TAXI~w~~n~GTA SA", 1200, 3);
    else if (!strcmp(cmdtext, "/room"))
    {
        roomReceipts[playerid] = 1;
        printf("Room receipt counter reset for player %d", playerid);
        for (new i; i < 2; i++)
        {
            SendClientMessage(playerid, -1, "Я {FF0000}не{FFFFFF} согласен");
            SendClientMessage(playerid, -1, "{0088FF}У вас {ffcc66}2 {0088ff}непрочитанных уведомлений {ffcc66}[ Y >> SMS ]");
        }
    }
    else if (!strcmp(cmdtext, "/burst"))
    {
        for (new i; i < 30; i++) SendClientMessage(playerid, -1, samples[i]);
    }
    else if (!strcmp(cmdtext, "/say"))
    {
        SendPlayerMessageToAll(playerid, "Я уже в пути.");
        SetPlayerChatBubble(playerid, "Я уже в пути.", -1, 40.0, 1500);
    }
    else return 0;
    return 1;
}

public OnDialogResponse(playerid, dialogid, response, listitem, inputtext[])
{
    printf("Dialog %d button %d row %d", dialogid, response, listitem);
    return 1;
}
public OnPlayerSelectedMenuRow(playerid, row)
{
    printf("Selected row %d", row);
    return 1;
}
public OnPlayerExitedMenu(playerid) { print("Menu exit"); return 1; }
public OnPlayerClickTextDraw(playerid, Text:clickedid) { printf("Global click %d", _:clickedid); return 1; }
public OnPlayerClickPlayerTextDraw(playerid, PlayerText:playertextid) { printf("Player click %d", _:playertextid); return 1; }
