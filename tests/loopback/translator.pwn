#include <open.mp>
#include "samples.inc"

// Loopback fixture only. Never log input text or dialog contents.
main() {}
new Menu:shop, Menu:mini, Text:banner, PlayerText:personal[MAX_PLAYERS];
new Text3D:replaceable, Text3D:clockLabel, seconds = 60;
new publicSign, privateSign[MAX_PLAYERS];

// Two adjacent wall panels north of spawn. Only the left panel is shared.
stock bool:WritePublicSign(const text[])
{
    return SetObjectMaterialText(publicSign, text, 0, OBJECT_MATERIAL_SIZE_512x512,
        "Arial", 52, true, 0xFFFFFFFF, 0xFF28497D, OBJECT_MATERIAL_TEXT_ALIGN_CENTER);
}

stock bool:ReplacePrivateSign(playerid, const text[])
{
    new old = privateSign[playerid];
    if (IsValidPlayerObject(playerid, old)) DestroyPlayerObject(playerid, old);
    new id = CreatePlayerObject(playerid, 19353, 1482.8, -1731.5, 14.25, 0.0, 0.0, 90.0, 40.0);
    privateSign[playerid] = id;
    printf("Player sign %d object %d -> %d", playerid, old, id);
    return IsValidPlayerObject(playerid, id) &&
        SetPlayerObjectMaterialText(playerid, id, text, 0, OBJECT_MATERIAL_SIZE_512x512,
            "Arial", 52, true, 0xFFFFDB7A, 0xFF513673, OBJECT_MATERIAL_TEXT_ALIGN_CENTER);
}

new const firstSign[] = "Вокзал\n24";

// The first 18 rows reproduce the visible player menu. Additional rows
// exercise scrolling. A missing second field stays absent on the wire.
new const playerMenuRows[][96] = {
    "{FF9900}Промокод",
    "{FF9900}Рефералы",
    "{99FF33}Аккаунт",
    "{CCCCCC}Языки",
    "{CCCCCC}Анимации",
    "{CCCCCC}Настройки чата",
    "{CCCCCC}Сменить место спавна",
    "{CCCCCC}Настройки спидометра",
    "{CCCCCC}Сим карта\t{99FF33}[ On ]",
    "{CCCCCC}Настройки оформления",
    "{CCCCCC}Лейблы кастомного транспорта\t{99FF33}[ On ]",
    "{CCCCCC}Автоматически запирать транспорт\t{99FF33}[ On ]",
    "{CCCCCC}Подсказки на работах\t{99FF33}[ On ]",
    "{CCCCCC}Звуковое уведомление дамага\t{FF5533}[ Off ]",
    "{444444}Статистика >>\t{FFFFFF}[ /stats ]",
    "{444444}Навыки >>\t{FFFFFF}[ /skill ]",
    "{444444}Потребности >>\t{FFFFFF}[ /needs ]",
    "{444444}Достижения >>\t{FFFFFF}[ /achieve ]",
    "{CCCCCC}Настройки управления",
    "{CCCCCC}Показывать имена игроков\t{99FF33}[ On ]",
    "{CCCCCC}Уведомления о сообщениях\t{FF5533}[ Off ]",
    "{CCCCCC}Принимать звонки\t{99FF33}[ On ]",
    "{CCCCCC}Музыка в транспорте\t{FF5533}[ Off ]",
    "{CCCCCC}Настройки камеры",
    "{CCCCCC}Звуки интерфейса\t{99FF33}[ On ]",
    "{CCCCCC}Показывать подсказки\t{FF5533}[ Off ]",
    "{444444}Инвентарь >>\t{FFFFFF}[ /inv ]",
    "{444444}Документы >>\t{FFFFFF}[ /docs ]",
    "{444444}Телефон >>\t{FFFFFF}[ /phone ]",
    "{444444}Личный транспорт >>\t{FFFFFF}[ /cars ]",
    "{444444}Недвижимость >>\t{FFFFFF}[ /house ]",
    "{444444}Список друзей >>\t{FFFFFF}[ /friends ]",
    "{444444}Работа >>\t{FFFFFF}[ /job ]",
    "{444444}Список команд >>\t{FFFFFF}[ /cmds ]",
    "{444444}Помощь >>\t{FFFFFF}[ /help ]",
    "{444444}Связаться с администрацией >>\t{FFFFFF}[ /report ]"
};
new playerMenuBody[4096];

// SanLtd display bytes for Чай (tea) and Скидка (discount).
new const tea[] = {141, 97, 157, 0};
new const discount[] = {67, 107, 156, 154, 107, 97, 0};

// Explicit UTF-8 keeps both questions independent of the Pawn source page.
// The upper field asks for the station in Russian, the lower for the airport in Korean.
new const stationUtf8[] = {
    208, 147, 208, 180, 208, 181, 32, 208, 178, 208, 190, 208, 186, 208, 183, 208, 176, 208, 187, 63, 0
};
new const airportUtf8[] = {
    234, 179, 181, 237, 149, 173, 236, 157, 128, 32, 236, 150, 180, 235, 148, 148, 236, 152, 136, 236, 154, 148, 63, 0
};

forward updateClock();
public updateClock()
{
    seconds = (seconds + 59) % 60;
    Update3DTextLabelText(clockLabel, -1, "{FFAA00}До старта 00:%02d", seconds);
    return 1;
}

public OnGameModeInit()
{
    for (new i; i < sizeof playerMenuRows; i++)
    {
        if (i) strcat(playerMenuBody, "\n");
        strcat(playerMenuBody, playerMenuRows[i]);
    }
    AddPlayerClass(0, 1481.0, -1740.0, 13.55, 0.0);
    shop = CreateMenu("Market", 2, 180.0, 90.0, 160.0, 120.0);
    if (!IsValidMenu(shop))
    {
        print("Market menu creation failed");
        return 0;
    }
    SetMenuColumnHeader(shop, 0, "Item");
    SetMenuColumnHeader(shop, 1, "Price");
    for (new i; i < 12; i++)
    {
        if (i == 10)
        {
            AddMenuItem(shop, 0, tea);
            AddMenuItem(shop, 1, discount);
            continue;
        }
        AddMenuItem(shop, 0, "Item %d", i);
        if (i == 3) AddMenuItem(shop, 1, "");
        else AddMenuItem(shop, 1, "%d$", i + 99);
    }
    DisableMenuRow(shop, 2);
    printf("Market menu %d columns %d rows %d/%d disabled %d row2 disabled %d",
        _:shop, GetMenuColumns(shop), GetMenuItems(shop, 0), GetMenuItems(shop, 1),
        _:IsMenuDisabled(shop), _:IsMenuRowDisabled(shop, 2));
    if (IsMenuDisabled(shop) || GetMenuColumns(shop) != 2 ||
        GetMenuItems(shop, 0) != 12 || GetMenuItems(shop, 1) != 12)
    {
        print("Market menu layout failed");
        return 0;
    }
    // Independent one-column control with ASCII only and no disabled rows.
    mini = CreateMenu("Test", 1, 200.0, 100.0, 180.0);
    if (!IsValidMenu(mini) || mini == shop)
    {
        print("Mini menu creation failed");
        return 0;
    }
    AddMenuItem(mini, 0, "One");
    AddMenuItem(mini, 0, "Two");
    printf("Mini menu %d columns %d rows %d disabled %d",
        _:mini, GetMenuColumns(mini), GetMenuItems(mini, 0), _:IsMenuDisabled(mini));
    if (IsMenuDisabled(mini) || GetMenuColumns(mini) != 1 || GetMenuItems(mini, 0) != 2)
    {
        print("Mini menu layout failed");
        return 0;
    }
    banner = TextDrawCreate(80.0, 70.0, "Press ~k~~PED_SPRINT~ to run");
    TextDrawFont(banner, TEXT_DRAW_FONT:1);
    TextDrawSetProportional(banner, true);
    TextDrawTextSize(banner, 540.0, 20.0);
    TextDrawSetSelectable(banner, true);
    replaceable = Create3DTextLabel("Касса", -1, 1483.0, -1737.0, 14.0, 40.0, 0);
    clockLabel = Create3DTextLabel("01:00", -1, 1481.0, -1737.0, 14.0, 40.0, 0);
    for (new i; i < 48; i++)
    {
        Create3DTextLabel(samples[i], -1, 1460.0 + 2.0 * (i % 12),
            -1756.0 + 8.0 * (i / 12), 14.0, 40.0, 0, false);
    }
    publicSign = CreateObject(19353, 1479.2, -1731.5, 14.25, 0.0, 0.0, 90.0, 40.0);
    new text[64], font[32], OBJECT_MATERIAL_SIZE:size;
    if (!IsValidObject(publicSign) || !WritePublicSign(firstSign) ||
        !GetObjectMaterialText(publicSign, 0, text, sizeof text, size, font, sizeof font) ||
        strcmp(text, firstSign) || strcmp(font, "Arial") || size != OBJECT_MATERIAL_SIZE_512x512)
    {
        print("Object material readback failed");
        return 0;
    }
    printf("Object material ready on object %d slot 0", publicSign);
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
    privateSign[playerid] = INVALID_OBJECT_ID;
    roomReceipts[playerid] = 0;
    personal[playerid] = CreatePlayerTextDraw(playerid, 80.0, 110.0, "SCORE");
    PlayerTextDrawSetProportional(playerid, personal[playerid], false);
    PlayerTextDrawTextSize(playerid, personal[playerid], 350.0, 20.0);
    PlayerTextDrawSetSelectable(playerid, personal[playerid], true);
    return 1;
}

public OnPlayerSpawn(playerid)
{
    SendClientMessage(playerid, -1, "Я {FF0000}не{FFFFFF} согласен");
    SendClientMessage(playerid, -1, "/d0 .. /d5, /commands, /commandtable, /menu, /draw, /glyph, /bind, /change, /hide, /game, /burst, /say, /reuse, /room");
    SendClientMessage(playerid, -1, "/game3 red tea, /game4 green discount. /gameglyph shows both. Use /game within 5 seconds to replace only red tea.");
    SendClientMessage(playerid, -1, "/minimenu opens Test with One and Two. /market or /menu opens Market. Row index 10 shows tea and discount.");
    SendClientMessage(playerid, -1, "Use /utf8 for UTF-8 chat and TextDraws, /latin for English or /burst for Windows-1251 chat. Detection is automatic.");
    SendClientMessage(playerid, -1, "Panels north of spawn: /signs, /signupdate, /signreuse, /signplain.");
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
    else if (!strcmp(cmdtext, "/signs"))
    {
        if (!WritePublicSign(firstSign) || !ReplacePrivateSign(playerid, "Аптека"))
            SendClientMessage(playerid, -1, "Could not create both signs. Check the fixture log.");
    }
    else if (!strcmp(cmdtext, "/signupdate"))
    {
        if (!WritePublicSign("Аэропорт\n42"))
            SendClientMessage(playerid, -1, "Could not update the public sign.");
    }
    else if (!strcmp(cmdtext, "/signreuse"))
    {
        if (!ReplacePrivateSign(playerid, "Больница"))
            SendClientMessage(playerid, -1, "Could not recreate the private sign.");
    }
    else if (!strcmp(cmdtext, "/signplain"))
    {
        if (!SetObjectMaterial(publicSign, 0, -1, "none", "none", 0xFF479361))
            SendClientMessage(playerid, -1, "Could not restore a regular wall material.");
    }
    else if (!strcmp(cmdtext, "/commands"))
        ShowPlayerDialog(playerid, 12, DIALOG_STYLE_LIST, "{CCCCCC}Меню {FF9900}игрока", playerMenuBody, "ОК", "Отмена");
    else if (!strcmp(cmdtext, "/commandtable"))
        ShowPlayerDialog(playerid, 14, DIALOG_STYLE_TABLIST, "{CCCCCC}Меню {FF9900}игрока", playerMenuBody, "ОК", "Отмена");
    else if (!strcmp(cmdtext, "/menu", true) || !strcmp(cmdtext, "/market", true) ||
        !strcmp(cmdtext, "/minimenu", true))
    {
        if (IsTextDrawVisibleForPlayer(playerid, banner))
        {
            CancelSelectTextDraw(playerid);
            TextDrawHideForPlayer(playerid, banner);
            PlayerTextDrawHide(playerid, personal[playerid]);
        }
        new Menu:previous = GetPlayerMenu(playerid);
        new Menu:requested = !strcmp(cmdtext, "/minimenu", true) ? mini : shop;
        if (previous == shop || previous == mini) HideMenuForPlayer(previous, playerid);
        // Hiding leaves the open.mp 1.4 initialization cache intact. Reapply
        // the existing row flag to resend the full Market layout on retries.
        if (requested == shop) DisableMenuRow(shop, 2);
        new bool:sent = ShowMenuForPlayer(requested, playerid);
        new Menu:current = GetPlayerMenu(playerid);
        printf("Menu %d request player %d state %d previous %d sent %d current %d",
            _:requested, playerid, _:GetPlayerState(playerid), _:previous, _:sent, _:current);
        if (!sent || current != requested) SendClientMessage(playerid, -1, "Menu request failed. Check the fixture log.");
        else if (requested == mini) SendClientMessage(playerid, -1, "Test menu sent. Select One or Two, or exit.");
        else SendClientMessage(playerid, -1, "Market menu sent. Select a row or exit.");
    }
    else if (!strcmp(cmdtext, "/draw"))
    {
        TextDrawShowForPlayer(playerid, banner);
        PlayerTextDrawShow(playerid, personal[playerid]);
        SelectTextDraw(playerid, 0xFFAA00FF);
    }
    else if (!strcmp(cmdtext, "/utf8", true) || !strcmp(cmdtext, "/latin", true))
    {
        if (IsTextDrawVisibleForPlayer(playerid, banner)) CancelSelectTextDraw(playerid);
        if (!strcmp(cmdtext, "/utf8", true))
        {
            for (new i; i < sizeof utf8Samples; i++) SendClientMessage(playerid, -1, utf8Samples[i]);
            TextDrawSetString(banner, stationUtf8);
            PlayerTextDrawSetString(playerid, personal[playerid], airportUtf8);
            SendClientMessage(playerid, -1, "Choose Russian (top) or Korean (bottom) as Server language and English as Your language. Check code page 65001 in startup.log.");
        }
        else
        {
            TextDrawSetString(banner, "Where is the station?");
            PlayerTextDrawSetString(playerid, personal[playerid], "Where is the airport?");
            SendClientMessage(playerid, -1, "Ctrl + Alt + T > Server language > English. Set Your language to Russian or Korean. ASCII works with any server encoding.");
        }
        TextDrawShowForPlayer(playerid, banner);
        PlayerTextDrawShow(playerid, personal[playerid]);
    }
    else if (!strcmp(cmdtext, "/glyph"))
    {
        // SanLtd display bytes for the same red field in both pools.
        new glyphs[] = {'~', 'r', '~', 141, 97, 157, '~', 'w', '~', 0};
        TextDrawSetString(banner, glyphs);
        PlayerTextDrawSetString(playerid, personal[playerid], glyphs);
    }
    else if (!strcmp(cmdtext, "/bind"))
    {
        new bound[48] = {'~', 'r', '~', 141, 97, 157, '~', 'w', '~', 0};
        strcat(bound, " ~k~~PED_SPRINT~");
        TextDrawSetString(banner, bound);
        PlayerTextDrawSetString(playerid, personal[playerid], bound);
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
    else if (!strcmp(cmdtext, "/gameglyph") || !strcmp(cmdtext, "/game3") || !strcmp(cmdtext, "/game4"))
    {
        // /game replaces style 3. Style 4 keeps its original deadline.
        new red[24] = "~r~", green[24] = "~g~";
        strcat(red, tea);
        strcat(red, "~w~");
        strcat(green, discount);
        strcat(green, "~w~");
        if (strcmp(cmdtext, "/game4")) GameTextForPlayer(playerid, red, 5000, 3);
        if (strcmp(cmdtext, "/game3")) GameTextForPlayer(playerid, green, 7000, 4);
    }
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
