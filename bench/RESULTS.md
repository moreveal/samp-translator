# Проверка перевода RU → EN, beta 5

60 придуманных игровых фраз. Первые 40 включают известную проблему с командой, последние 20 составлены отдельно после первого прогона. Это ручная оценка смысла одним проверяющим. Засчитывал реплику, если игрок поймёт действие, объект, направление и отрицание. Допускал неловкую грамматику. Двусмысленные инструкции считал ошибкой. Например, «закрыть машину» в сценарии означает запереть. Знак × отмечает незачёт. Пограничные случаи можно перепроверить ниже. Это не оценка всех серверов, языков и направлений.

| Модель, режим | Первые 40 | Новые 20 | Всего | Медиана / p95, первые 40, мс | Медиана / p95, новые 20, мс |
|---|---:|---:|---:|---:|---:|
| Firefox, быстрый | 30 | 16 | 46/60 (76,7%) | 72 / 108 | 84 / 123 |
| Firefox, поиск по 3 вариантам | 30 | 16 | 46/60 (76,7%) | 173 / 272 | 200 / 334 |
| OPUS-MT, CTranslate2 INT8, 1 | 28 | 14 | 42/60 (70%) | 38 / 58 | 39 / 56 |
| OPUS-MT, CTranslate2 INT8, 4 | 28 | 13 | 41/60 (68,3%) | 55 / 80 | 57 / 93 |

Intel Core i7-14700KF, Windows, CPU. Прогрев и три прохода без кеша результатов. Замер от запроса до ответа на одну фразу. Firefox включает передачу через каналы процесса, OPUS вызывается напрямую из Python. Задержка игры, загрузка весов и очередь сюда не входят. Пиковая рабочая память процесса Firefox около 55 МиБ, у стенда CTranslate2 с Python около 349 МиБ. Сравнение памяти ориентировочное из-за разных оболочек. Файлы моделей одного направления занимают около 31 и 150 МиБ соответственно. GPU не проверялся.

Для повторения нужен собранный x64 worker, установленный ru-en и отдельное окружение стенда с psutil, ctranslate2 4.9.5 и sentencepiece 0.2.1 или новее. Использован [OPUS-MT в формате CTranslate2](https://huggingface.co/gaudi/opus-mt-ru-en-ctranslate2/tree/d5c98dcc59a677e768e00ab6e29fbdea80a53729) в target/opus с config.json, shared_vocabulary.json, source.spm, target.spm и model.bin. Запуск из корня проекта через python bench/run.py с путём к папке models в первом аргументе. Переменная SAMP_SPLIT принимает rp или unseen. Скрипт передаёт только исходные фразы. Английские описания смысла предназначены для оценки. Стенд не входит в ASI.

## rp

| № | Ввод | Firefox | Firefox 3 | OPUS 1 | OPUS 4 |
|---|---|---|---|---|---|
| 1 | Не существует такой команды. | × There is no such team. | × There is no such team. | × There's no such a team. | × There's no such a team. |
| 2 | Введите команду ещё раз. | Enter the command again. | Enter the command again. | × Bring the team back in. | × Enter the team again. |
| 3 | У вас нет прав на использование этой команды. | × You have no rights to use this team. | × You have no rights to use this team. | × You have no right to use this team. | × You have no right to use this team. |
| 4 | Пригласить игрока в команду | Invite a player to the team | Invite a player to the team | Invite a player to the team | Invite a player to the team |
| 5 | Вы вышли из организации. | You're out of the organization. | You're out of the organization. | You're out of the organization. | You're out of the organization. |
| 6 | Вы не состоите во фракции. | You are not in a faction. | You are not in a faction. | You're not part of the faction. | You're not part of the faction. |
| 7 | Ваша заявка принята. | Your application is accepted. | Your application is accepted. | Your application is accepted. | Your application is accepted. |
| 8 | Квесты | Quests | Quests | Quests | Quests |
| 9 | Нажмите клавишу действия. | Press the action key. | Press the action key. | Press the action key. | Press the action key. |
| 10 | У вас есть непрочитанное уведомление. | You have an unread notification. | You have an unread notification. | You have an unread notice. | You have an unread notice. |
| 11 | До окончания аренды осталось пять минут. | There are five minutes left until the end of the lease. | There are five minutes left until the end of the lease. | Five minutes till the lease is over. | Five minutes to the end of the lease. |
| 12 | Недостаточно средств на счёте. | Not enough money in the account. | Not enough money in the account. | There's not enough money on the account. | There's not enough money on the account. |
| 13 | Деньги зачислены на ваш банковский счёт. | The money is credited to your bank account. | The money is credited to your bank account. | The money is on your bank account. | The money's in your bank account. |
| 14 | Оплатите штраф в ближайшем банкомате. | Pay the fine at the nearest ATM. | Pay the fine at the nearest ATM. | Pay the fine at the nearest ATM. | Pay the fine at the nearest ATM. |
| 15 | Вы не можете продать чужую машину. | You can't sell someone else's car. | You can't sell someone else's car. | You can't sell someone else's car. | You can't sell someone else's car. |
| 16 | Двигатель заглох. | The engine stalled. | The engine stalled. | × Engine's dead. | × Engine's shut down. |
| 17 | У вас закончился бензин. | You're out of gas. | You're out of gas. | You're out of gas. | You're out of gas. |
| 18 | Пристегните ремень безопасности. | Fasten your seat belt. | Fasten your seat belt. | Put on your seat belt. | Put your seat belt on. |
| 19 | Не глуши двигатель. | × Don't silence the engine. | × Do not silence the engine. | × Don't lose the engine. | × Don't lose the engine. |
| 20 | Где можно арендовать машину? | Where can I rent a car? | Where can I rent a car? | Where can I rent a car? | Where can I rent a car? |
| 21 | Подвезёшь до вокзала? | × Can you take you to the station? | × Can you take you to the station? | Can you give me a ride to the train station? | Can you give me a ride to the train station? |
| 22 | Я у входа в больницу. | I'm at the entrance to the hospital. | I'm at the entrance to the hospital. | I'm at the hospital entrance. | I'm at the entrance to the hospital. |
| 23 | Забери меня у мэрии. | × Take me from the City Hall. | × Take me from City Hall. | × Take me to the city hall. | × Take me away from City Hall. |
| 24 | Поверни направо после моста. | Turn right after the bridge. | Turn right after the bridge. | Turn right after the bridge. | Turn right after the bridge. |
| 25 | Не стреляй, я свой! | × Don't shoot, I'm mine! | × Don't shoot, I'm mine! | × Don't shoot, I'm mine! | × Don't shoot, I'm mine! |
| 26 | Подними руки и не двигайся! | Raise your hands and don't move! | Raise your hands and don't move! | Put your hands up and don't move! | Put your hands up and don't move! |
| 27 | Он уехал в сторону порта. | He left in the direction of the port. | He left in the direction of the port. | He's gone to the port. | He's gone to the port. |
| 28 | Покажите водительское удостоверение. | Show the driver's license. | Show the driver's license. | Show me your driver's license. | Show me your driver's license. |
| 29 | Вас объявили в розыск. | × You've been wanted. | × You've been wanted. | × You've been wanted. | × You've been wanted. |
| 30 | Снимите с меня наручники. | Get my handcuffs off. | Get my handcuffs off. | Get my cuffs off me. | Get the cuffs off me. |
| 31 | Врач уже в пути. | The doctor is on the way. | The doctor is on the way. | The doctor's on his way. | The doctor's on his way. |
| 32 | Мне нужна аптечка. | × I need a medicine cabinet. | × I need a medicine cabinet. | I need a first aid kit. | I need a first aid kit. |
| 33 | Продам дом у пляжа, торг уместен. | I sell a house by the beach, bargaining is appropriate. | I sell a house by the beach, bargaining is appropriate. | × I'll sell the house by the beach, the sale is good. | × I'll sell the house by the beach, it's a good deal. |
| 34 | Куплю тачку недорого. | I'll buy a car inexpensive. | I'll buy a car inexpensive. | I'll buy a cheap car. | I'm gonna buy a cheap car. |
| 35 | Скинь метку на карте. | × Throw the mark on the map. | × Throw the mark on the map. | × Put the mark on the map. | × Put the mark on the map. |
| 36 | Кто на смене? | Who's on the shift? | Who's on the shift? | Who's on shift? | Who's on shift? |
| 37 | Я скоро вернусь, не уходи. | I'll be right back, don't leave. | I'll be right back, don't leave. | I'll be right back. Don't go. | I'll be right back. Don't go. |
| 38 | Можно без микрофона? | × Can I have no microphone? | × Can I have no microphone? | × Can I have a microphone? | × Can we not have a microphone? |
| 39 | Ты меня слышишь? | You hear me? | Do you hear me? | Can you hear me? | Can you hear me? |
| 40 | Спасибо, выручил! | Thank you, helped out! | Thanks, bailed out! | × Thanks, I got it! | × Thanks, I got it! |

## unseen

| № | Ввод | Firefox | Firefox 3 | OPUS 1 | OPUS 4 |
|---|---|---|---|---|---|
| 1 | Такой команды нет в списке. | × Such a team is not on the list. | × Such a team is not on the list. | × That's not a team on the list. | × A team like this isn't on the list. |
| 2 | Эта команда доступна только администраторам. | This command is only available to administrators. | This command is only available to administrators. | × This team is only available to administrators. | × This team is only available to administrators. |
| 3 | Ваша команда победила в матче. | Your team won the match. | Your team won the match. | Your team won the match. | Your team won the match. |
| 4 | Выйди из машины и покажи паспорт. | Get out of the car and show your passport. | Get out of the car and show your passport. | Get out of the car and show me your passport. | Get out of the car and show me your passport. |
| 5 | Не двигайся, пока я не вернусь. | Don't move until I get back. | Don't move until I get back. | Don't move until I get back. | Don't move until I get back. |
| 6 | Мне надо в аэропорт, сколько возьмёшь? | I need to go to the airport, how much will you take? | I have to go to the airport, how much will you take? | I gotta get to the airport, how much? | I have to go to the airport, how much do you want? |
| 7 | Меня сбила машина. | I was hit by a car. | I was hit by a car. | I got hit by a car. | I got hit by a car. |
| 8 | Вызовите скорую помощь! | Call an ambulance! | Call an ambulance! | Call an ambulance! | Call an ambulance! |
| 9 | Можно оплатить картой? | Can I pay with the card? | Can I pay with the card? | Can I pay with a card? | Can I pay with a card? |
| 10 | До зарплаты осталось две минуты. | There are two minutes left before the salary. | There are two minutes left before the salary. | × Two minutes to pay. | × Two minutes to pay. |
| 11 | У вас нет лицензии на оружие. | You don't have a gun license. | You don't have a gun license. | You don't have a license for a gun. | You don't have a gun license. |
| 12 | Не забудь закрыть машину. | × Don't forget to close the car. | × Don't forget to close the car. | × Don't forget to close the car. | × Don't forget to close the car. |
| 13 | Сажай его на заднее сиденье. | Put him in the back seat. | Put him in the back seat. | Put him in the back seat. | Put him in the back seat. |
| 14 | Где тут ближайшая заправка? | Where's the nearest gas station? | Where's the nearest gas station? | Where's the nearest gas station? | Where's the nearest gas station? |
| 15 | Еду за тобой, стой на месте. | I'm coming for you, stay where you are. | I'm coming for you, stand still. | I'm coming for you, stay put. | × I'm going after you. Stay where you are. |
| 16 | Вы превысили скорость. | You've exceeded the speed. | You've exceeded the speed. | You're speeding. | × You're out of speed. |
| 17 | Ваш автомобиль эвакуировали. | × Your car was evacuated. | × Your car was evacuated. | × Your car was evacuated. | × Your car was evacuated. |
| 18 | Патроны закончились. | × The bullets are over. | × The bullets are over. | × The bullets are over. | We're out of bullets. |
| 19 | Дай мне свою рацию. | Give me your radio. | Give me your radio. | Give me your radio. | Give me your radio. |
| 20 | Давай встретимся у банка через десять минут. | Let's meet at the bank in ten minutes. | Let's meet at the bank in ten minutes. | Let's meet at the bank in ten minutes. | Let's meet at the bank in ten minutes. |
