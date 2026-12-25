# RU → EN на RTX 5070

Ручная оценка сохранения смысла, один проверяющий. Те же 60 коротких строк и критерии, что в [первом прогоне](RESULTS.md). Неоднозначные действия и утрата важного уточнения считаются ошибкой. Семь фраз с «команд» исключены во втором срезе вместе со спортивными значениями. Выборка мала и не даёт надёжной оценки качества на других серверах. × отмечает незачёт.

| Модель | Все | Без «команд» | p50 / p95, мс | Память процесса / прирост занятой VRAM, МиБ | Модель, МиБ |
|---|---:|---:|---:|---:|---:|
| Firefox | 46/60 (76.7%) | 42/53 (79.2%) | см. первый прогон | 55 / — | 31 |
| MADLAD-400 3B | 51/60 (85.0%) | 44/53 (83.0%) | 107.45 / 155.66 | 3067 / 2919 | 2823 |
| NLLB 600M | 43/60 (71.7%) | 39/53 (73.6%) | 42.82 / 65.11 | 854 / 1072 | 601 |
| OPUS | 42/60 (70.0%) | 40/53 (75.5%) | 17.79 / 24.69 | 748 / 362 | 150 |
| M2M100 418M | 26/60 (43.3%) | 25/53 (47.2%) | 37.7 / 58.72 | 760 / 619 | 471 |

CTranslate2 4.9.5, INT8 с вычислениями FP16, один вариант, один запрос за раз, три прохода после прогрева. Замер включает токенизацию. Пиковая рабочая память включает Python. Разница VRAM по NVML отражает всю карту, включая другие процессы. Firefox взят из предыдущего прогона на CPU. В игре GPU не испытывался. Первая фраза с загрузкой MADLAD заняла 3,03 с. Скрипты [загрузки](fetch_models.py) и [замера](compare.py) служат только стенду. Запуск из корня проекта через python bench/compare.py madlad cuda после python bench/fetch_models.py, OPUS использует файлы первого прогона. Окружение Windows с Python 3.11, CTranslate2, SentencePiece, psutil, nvidia-ml-py, nvidia-cublas-cu12 12.8.4.1 и nvidia-cuda-runtime-cu12 12.8.90.

TC-Big исключён из стенда и поставки. На 60 репликах выигрыш относительно Firefox составил один ответ. Поддержка отдельных направлений не оправдывает ещё один режим. У [NLLB](https://huggingface.co/facebook/nllb-200-distilled-600M) ограничение NC. Перед выпуском проверить лицензии всех компонентов.

## Вариант установки без своего сервера

Сохранить CPU по умолчанию. Отдельный x64-процесс проверяет наличие NVIDIA, драйвер и свободную память. До загрузки показать размер отсутствующих компонентов и место после распаковки. Выбор «Скачать» запускает фоновую очередь. В меню одна строка прогресса с объёмом, оценкой времени по сглаженной скорости и отменой. До появления достоверной оценки показывать только объём. Скрытие меню сохраняет загрузку.

Использовать версии и SHA-256 из манифеста сборки. Для Windows x64 в [манифесте NVIDIA](https://developer.download.nvidia.com/compute/cuda/redist/redistrib_12.8.1.json) архивы cuda_cudart и libcublas вместе занимают 566 698 679 байт. Условия [NVIDIA](https://docs.nvidia.com/cuda/eula/index.html) проверить для выбранного способа доставки. Модели получать из закреплённых ревизий источников. Не запускать удалённый код. Докачка через Range при совпадении версии, проверка SHA-256, распаковка разрешённых файлов в отдельную папку, тестовый перевод и переключение после успеха. Не менять PATH системы, драйвер и каталог игры вне папки мода. Отказ сети, неподдерживаемый драйвер, нехватка памяти и повреждение файлов оставляют активным CPU. Следующая проверка — скорость кадра и задержка на нагрузке, восстановление после разрыва и выгрузка при выходе. Не включено в beta 6.

## Ответы

| № | Ввод | Firefox | MADLAD-400 3B | NLLB 600M | OPUS | M2M100 418M |
|---|---|---|---|---|---|---|
| 1 | Не существует такой команды. | × There is no such team. | There is no such command. | × There's no such team. | × There's no such thing as a team. | × There is no such team. |
| 2 | Введите команду ещё раз. | Enter the command again. | Enter the command again. | × Get the team back in. | × Bring the team back in. | × Enter the team again. |
| 3 | У вас нет прав на использование этой команды. | × You have no rights to use this team. | You do not have permission to use this command. | You have no right to use this command. | × You have no right to use this team. | × You have no right to use this team. |
| 4 | Пригласить игрока в команду | Invite a player to the team | Invite a player to a team | Invite a player to the team | Invite a player to the team | × Calling the player to the team |
| 5 | Вы вышли из организации. | You're out of the organization. | You left the organization. | You're out of the organization. | You're out of the organization. | You have left the organization. |
| 6 | Вы не состоите во фракции. | You are not in a faction. | × You are not a faction. | You're not in a faction. | You're not part of the faction. | × You are not a faction. |
| 7 | Ваша заявка принята. | Your application is accepted. | Your request has been accepted. | Your application is accepted. | Your application is accepted. | Your application was accepted. |
| 8 | Квесты | Quests | Quests | × The Quest | Quests | Quests |
| 9 | Нажмите клавишу действия. | Press the action key. | Press the action key. | Press the action key. | Press the action key. | Press the action key. |
| 10 | У вас есть непрочитанное уведомление. | You have an unread notification. | You have an unread notification. | You have an unread notice. | You have an unread notice. | You have an unreaded notice. |
| 11 | До окончания аренды осталось пять минут. | There are five minutes left until the end of the lease. | Five minutes to the end of the rental. | Five minutes left until the lease is over. | Five minutes to the end of the lease. | It remains five minutes until the lease is completed. |
| 12 | Недостаточно средств на счёте. | Not enough money in the account. | There are not enough funds in the account. | There's not enough money in the account. | There's not enough money on the account. | Lack of money on the account. |
| 13 | Деньги зачислены на ваш банковский счёт. | The money is credited to your bank account. | The money is credited to your bank account. | The money is in your bank account. | The money is on your bank account. | × Money is included in your bank account. |
| 14 | Оплатите штраф в ближайшем банкомате. | Pay the fine at the nearest ATM. | Pay the fine at the nearest ATM. | Pay the fine at the nearest ATM. | Pay the fine at the nearest ATM. | × Pay the fine at the nearest bank. |
| 15 | Вы не можете продать чужую машину. | You can't sell someone else's car. | You can't sell someone else's car. | You can't sell someone else's car. | You can't sell someone else's car. | × You can’t sell a car. |
| 16 | Двигатель заглох. | The engine stalled. | × Engine shut down. | × The engine is dead. | × Engine's shut down. | × The engine is shrinking. |
| 17 | У вас закончился бензин. | You're out of gas. | You're out of gas. | You're out of gas. | You're out of gas. | The gasoline has finished. |
| 18 | Пристегните ремень безопасности. | Fasten your seat belt. | Fasten the seat belt. | Put your seat belts on. | Put on your seat belt. | Close the safety belt. |
| 19 | Не глуши двигатель. | × Don't silence the engine. | Don't shut down the engine. | Don't shut the engine down. | × Don't lose the engine. | × The engine does not hide. |
| 20 | Где можно арендовать машину? | Where can I rent a car? | Where can I rent a car? | Where can I rent a car? | Where can I rent a car? | Where can I rent a car? |
| 21 | Подвезёшь до вокзала? | × Can you take you to the station? | Can you take me to the station? | Can you give me a lift to the station? | Can you give me a ride to the train station? | × Do you take it to the station? |
| 22 | Я у входа в больницу. | I'm at the entrance to the hospital. | I'm at the entrance to the hospital. | I'm at the hospital entrance. | I'm at the hospital entrance. | I am at the entrance to the hospital. |
| 23 | Забери меня у мэрии. | × Take me from the City Hall. | Pick me up at the city hall. | × Take me to the town hall. | × Take me away from the city hall. | × Take me to the mayor. |
| 24 | Поверни направо после моста. | Turn right after the bridge. | Turn right after the bridge. | Turn right after the bridge. | Turn right after the bridge. | × Go straight behind the bridge. |
| 25 | Не стреляй, я свой! | × Don't shoot, I'm mine! | × Don't shoot, I'm my own! | × Don't shoot me, I'm mine! | × Don't shoot, I'm mine! | × Don’t shoot, I’m yours. |
| 26 | Подними руки и не двигайся! | Raise your hands and don't move! | Put your hands up and don't move! | Put your hands up and stay still! | Put your hands up and don't move! | × Lose your hands and don’t move. |
| 27 | Он уехал в сторону порта. | He left in the direction of the port. | He's gone to the harbor. | He's heading for the harbor. | He's gone to the port. | He went to the port. |
| 28 | Покажите водительское удостоверение. | Show the driver's license. | Show me your driver's license. | Show me your driver's license. | Show me your driver's license. | Show your driver’s license. |
| 29 | Вас объявили в розыск. | × You've been wanted. | You're wanted. | You've been placed on the wanted list. | × You've been wanted. | × You were announced in search. |
| 30 | Снимите с меня наручники. | Get my handcuffs off. | Take my handcuffs off. | Take off my cuffs. | Get my cuffs off me. | × Take my gloves off. |
| 31 | Врач уже в пути. | The doctor is on the way. | The doctor's on his way. | The doctor's on his way. | The doctor's on his way. | The doctor is on the way. |
| 32 | Мне нужна аптечка. | × I need a medicine cabinet. | I need a first aid kit. | × I need a pharmacy. | I need a first aid kit. | × I need a pharmacy. |
| 33 | Продам дом у пляжа, торг уместен. | I sell a house by the beach, bargaining is appropriate. | × I sell house by the beach, the deal is appropriate. | × I'm selling the beach house, the deal's good. | × I'll sell the house by the beach, the sale is good. | × I sell a house on the beach, the store is suitable. |
| 34 | Куплю тачку недорого. | I'll buy a car inexpensive. | I'll buy a car cheap. | I'll buy a car cheap. | I'll buy a cheap car. | × I buy a cheap piece. |
| 35 | Скинь метку на карте. | × Throw the mark on the map. | × Remove the mark on the map. | × Throw a tag on the map. | × Put the mark on the map. | × Download the mark on the map. |
| 36 | Кто на смене? | Who's on the shift? | × Who's next? | Who's on the shift? | Who's on shift? | × Who is in change? |
| 37 | Я скоро вернусь, не уходи. | I'll be right back, don't leave. | I'll be back soon, don't leave. | I'll be back soon, so don't you leave. | I'll be right back. Don't go. | I will come back soon, don’t go. |
| 38 | Можно без микрофона? | × Can I have no microphone? | Can I go without the microphone? | × Can I have a microphone? | × Can I have a microphone? | Can it be without a microphone? |
| 39 | Ты меня слышишь? | You hear me? | Can you hear me? | Can you hear me? | Can you hear me? | Do you hear me? |
| 40 | Спасибо, выручил! | Thank you, helped out! | Thanks, you saved me! | × Thank you, I'm back! | × Thanks, I got it! | × Thanks, I gave it out! |
| 41 | Такой команды нет в списке. | × Such a team is not on the list. | This command is not listed. | × That's not the team on the list. | × That's not a team on the list. | × This team is not on the list. |
| 42 | Эта команда доступна только администраторам. | This command is only available to administrators. | This command is available only to administrators. | This command is only available to administrators. | × This team is only available to administrators. | × This team is only available to administrators. |
| 43 | Ваша команда победила в матче. | Your team won the match. | Your team won the match. | Your team won the game. | Your team won the match. | Your team won the match. |
| 44 | Выйди из машины и покажи паспорт. | Get out of the car and show your passport. | Get out of the car and show your passport. | Get out of the car and show me your passport. | Get out of the car and show me your passport. | Get out of the car and show your passport. |
| 45 | Не двигайся, пока я не вернусь. | Don't move until I get back. | Don't move until I'm back. | Don't move until I get back. | Don't move until I get back. | Don’t move until I come back. |
| 46 | Мне надо в аэропорт, сколько возьмёшь? | I need to go to the airport, how much will you take? | I need to go to the airport. How much do you take? | I need to get to the airport, how much do you take? | I gotta get to the airport, how much? | I need to go to the airport, how much do you take? |
| 47 | Меня сбила машина. | I was hit by a car. | I was hit by a car. | I got hit by a car. | I got hit by a car. | I was struck by the car. |
| 48 | Вызовите скорую помощь! | Call an ambulance! | Call an ambulance! | Call for an ambulance! | Call an ambulance! | × Call the emergency! |
| 49 | Можно оплатить картой? | Can I pay with the card? | Can I pay by card? | Can I pay by card? | Can I pay with a card? | Can I pay with the card? |
| 50 | До зарплаты осталось две минуты. | There are two minutes left before the salary. | × Two minutes to pay. | × Two minutes to pay. | × Two minutes to pay. | × There are two minutes left to pay. |
| 51 | У вас нет лицензии на оружие. | You don't have a gun license. | You don't have a gun license. | You don't have a license to own a gun. | You don't have a license for a gun. | You have no weapons license. |
| 52 | Не забудь закрыть машину. | × Don't forget to close the car. | Don't forget to lock the car. | Don't forget to lock the car. | × Don't forget to close the car. | × Do not forget to close the car. |
| 53 | Сажай его на заднее сиденье. | Put him in the back seat. | Put him in the back seat. | Put him in the back seat. | Put him in the back seat. | × Put it on the back seat. |
| 54 | Где тут ближайшая заправка? | Where's the nearest gas station? | Where's the nearest gas station? | Where's the nearest gas station? | Where's the nearest gas station? | × Where is the nearest supply? |
| 55 | Еду за тобой, стой на месте. | I'm coming for you, stay where you are. | × I'm coming after you, stay where you are. | × I'll follow you. Stay right where you are. | I'm coming for you, stay put. | × I’m going to follow you, stand on your place. |
| 56 | Вы превысили скорость. | You've exceeded the speed. | You're overspeeding. | × You're out of speed. | You're speeding. | You have exceeded the speed. |
| 57 | Ваш автомобиль эвакуировали. | × Your car was evacuated. | × Your car has been evacuated. | × Your car has been evacuated. | × Your car was evacuated. | × Your car was evacuated. |
| 58 | Патроны закончились. | × The bullets are over. | I'm out of ammunition. | We're out of ammo. | × The bullets are out. | × The patron is over. |
| 59 | Дай мне свою рацию. | Give me your radio. | Give me your radio. | × Give me your ration. | Give me your radio. | × Give me your reason. |
| 60 | Давай встретимся у банка через десять минут. | Let's meet at the bank in ten minutes. | Let's meet at the bank in ten minutes. | Let's meet at the bank in ten minutes. | Let's meet at the bank in ten minutes. | We will meet at the bank in 10 minutes. |
