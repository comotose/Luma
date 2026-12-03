const savePrefs = () =>
  `<footer><button class="primary">${t("Сохранить настройки", "Save settings")}</button></footer>`;
const num = (id, v, lo, hi) =>
  input(id, v, `type="number" required min="${lo}" max="${hi}"`);
function triggerFields(id) {
  const v = opt()[id];
  return group(
    id === "idle"
      ? t("Простой", "Idle")
      : t("Блокировка Windows", "Windows session lock"),
    field(t("Включено", "Enabled"), ck(`${id}On`, v.enabled)) +
      field(
        t("Задержка, мин", "Delay, min"),
        num(`${id}Delay`, v.delay, id === "idle" ? 1 : 0, 1440),
      ) +
      field(
        t("Экраны", "Displays"),
        select(`${id}Target`, displayChoices(), v.target),
      ) +
      field(
        t("Действие", "Action"),
        select(
          `${id}Profile`,
          [["", t("Задать процент", "Set percentage")], ...profileChoices()],
          v.profile,
        ),
      ) +
      field(
        t("Яркость, %", "Brightness, %"),
        num(`${id}Level`, v.level, 0, 100),
        t("Для действия «Задать процент».", "For the set-percentage action."),
      ),
  );
}
function conditionsPage() {
  return `<form id="prefs"><p class="note">${t("При возвращении восстанавливаются прежние уровни или профиль, назначенный расписанием за это время. Блокировка имеет приоритет над простоем.", "On return, Luma restores the previous levels or the profile scheduled while you were away. Lock takes priority over idle.")}</p>${triggerFields("idle")}${triggerFields("lock")}<p class="note">${t("На защищённом экране блокировки Windows работает аппаратная подсветка. Программный слой виден только на рабочем столе.", "On the Windows lock screen only hardware brightness applies. Software dimming is visible on the desktop.")}</p>${savePrefs()}</form>`;
}
const cities = [
  ["Екатеринбург", "Yekaterinburg", 56.84, 60.6],
  ["Москва", "Moscow", 55.76, 37.62],
  ["Санкт-Петербург", "Saint Petersburg", 59.94, 30.31],
  ["Лондон", "London", 51.51, -0.13],
  ["Берлин", "Berlin", 52.52, 13.41],
  ["Нью-Йорк", "New York", 40.71, -74.01],
  ["Токио", "Tokyo", 35.68, 139.69],
];
function settingsPage() {
  const o = opt(),
    c = cfg(),
    key = (id, label) =>
      field(label, input(id, c[id], `data-key aria-label="${label}"`));
  return `<form id="prefs">${group(
    t("Оформление", "Appearance"),
    field(
      t("Язык", "Language"),
      select(
        "lang",
        [
          ["system", t("Как в Windows", "Windows default")],
          ["ru", "Русский"],
          ["en", "English"],
        ],
        o.language,
      ),
    ) +
      field(
        t("Тема", "Theme"),
        select(
          "theme",
          [
            ["system", t("Как в Windows", "Windows default")],
            ["dark", t("Тёмная", "Dark")],
            ["light", t("Светлая", "Light")],
          ],
          c.theme,
        ),
      ),
  )}
 ${group(
   t("Управление", "Controls"),
   field(
     t("Запускать при входе в Windows", "Start at sign-in"),
     ck("startup", c.startup),
   ) +
     field(
       t("Шаг, %", "Step, %"),
       num("step", c.step, 1, 25),
       t(
         "Колесо над значком трея меняет яркость всех экранов.",
         "Scroll over the tray icon to adjust all displays.",
       ),
     ) +
     field(t("Горячие клавиши", "Global shortcuts"), ck("hotkeys", c.hotkeys)) +
     field(
       t("Цель горячих клавиш", "Shortcut target"),
       select(
         "keyTarget",
         [
           ...displayChoices(),
           ["cursor", t("Экран под курсором", "Display under pointer")],
         ],
         o.key_target,
       ),
     ) +
     key("up", t("Увеличить яркость", "Increase brightness")) +
     key("down", t("Уменьшить яркость", "Decrease brightness")) +
     key("toggle", t("Открыть ползунки", "Show sliders")),
 )}
 ${group(
   t("Переходы и солнце", "Transitions and daylight"),
   field(
     t("Переход по расписанию, с", "Scheduled transition, seconds"),
     num("fade", o.fade, 0, 600),
     t("0 — мгновенно.", "0 applies immediately."),
   ) +
     field(
       t("Выбрать город", "Choose city"),
       select(
         "cityPreset",
         [
           ["", t("Ввести вручную", "Enter manually")],
           ...cities.map((city, i) => [String(i), city[state.en ? 1 : 0]]),
         ],
         "",
       ),
     ) +
     field(
       t("Название города", "City name"),
       input("city", o.city, 'maxlength="80"'),
     ) +
     field(
       t("Широта", "Latitude"),
       input(
         "lat",
         o.latitude,
         'type="number" step="any" min="-90" max="90" required',
       ),
     ) +
     field(
       t("Долгота", "Longitude"),
       input(
         "lon",
         o.longitude,
         'type="number" step="any" min="-180" max="180" required',
       ),
       t(
         "Расчёт на устройстве, время компьютера.",
         "Calculated locally in the computer’s time zone.",
       ),
     ),
 )}
 ${group(
   t("Перенос и обновления", "Transfer and updates"),
   `<div class="setting"><strong>${t("Профили, правила и сочетания", "Profiles, rules and shortcuts")}</strong><div>${btn("export", t("Экспорт", "Export"))} ${btn("import", t("Импорт", "Import"))}</div></div>` +
     field(
       t("Репозиторий релизов GitHub", "GitHub release repository"),
       input(
         "repo",
         o.repository,
         'placeholder="owner/repository" maxlength="201"',
       ),
     ) +
     field(
       t("Проверять раз в сутки", "Check daily"),
       ck("background", o.background_updates),
       t(
         "Проверяется только сохранённый репозиторий.",
         "Only the saved repository is checked.",
       ),
     ) +
     `<div class="setting"><span>Luma 1.0.0<small>${esc(state.update || "")}</small></span>${btn("updates", t("Проверить обновления", "Check updates"))}</div>`,
 )}
 ${savePrefs()}</form>`;
}
function savePreferences() {
  const c = cfg(),
    o = structuredClone(opt());
  let data = {
    theme: c.theme,
    step: c.step,
    hotkeys: c.hotkeys,
    up: c.up,
    down: c.down,
    toggle: c.toggle,
    startup: c.startup,
  };
  if (page === "conditions") {
    for (const id of ["idle", "lock"])
      o[id] = {
        enabled: $("#" + id + "On").checked,
        delay: +$("#" + id + "Delay").value,
        target: $("#" + id + "Target").value,
        profile: $("#" + id + "Profile").value,
        level: +$("#" + id + "Level").value,
      };
  } else {
    Object.assign(o, {
      language: $("#lang").value,
      key_target: $("#keyTarget").value,
      fade: +$("#fade").value,
      city: $("#city").value.trim(),
      latitude: +$("#lat").value,
      longitude: +$("#lon").value,
      repository: $("#repo")
        .value.trim()
        .replace(/^https:\/\/github\.com\//i, "")
        .replace(/\/$/, ""),
      background_updates: $("#background").checked,
    });
    Object.assign(data, {
      theme: $("#theme").value,
      step: +$("#step").value,
      hotkeys: $("#hotkeys").checked,
      up: $("#up").value,
      down: $("#down").value,
      toggle: $("#toggle").value,
      startup: $("#startup").checked,
    });
  }
  dirty = false;
  send("settings", { ...data, options: o });
}
function showImport() {
  const b = state.importing;
  modal(
    t("Импорт и сопоставление экранов", "Import and match displays"),
    `<p>${t("Импорт заменит профили, правила и горячие клавиши. Расписание будет приостановлено.", "Import replaces profiles, rules and shortcuts. The schedule will be paused.")}</p>` +
      Object.entries(b.monitors)
        .map(([id, n], i) =>
          field(
            n,
            select(
              "map" + i,
              [["", t("Пропустить", "Skip")], ...displayChoices().slice(1)],
              state.screens.some((s) => s.id === id) ? id : "",
            ),
          ),
        )
        .join(""),
    () => {
      let mapping = {};
      Object.keys(b.monitors).forEach(
        (id, i) => (mapping[id] = $("#map" + i).value),
      );
      const values = Object.values(mapping).filter(Boolean);
      if (new Set(values).size !== values.length) {
        notice(t("Выберите разные экраны", "Choose different displays"));
        return false;
      }
      send("import_apply", { mapping });
    },
    t("Импортировать", "Import"),
  );
}
function device(id) {
  const s = state.screens.find((s) => s.id === id),
    p = cfg().devices[id] || {},
    soft = s.mode === "Затемнение";
  modal(
    t("Параметры экрана", "Display preferences"),
    field(
      t("Название", "Name"),
      input(
        "alias",
        p.name || "",
        `maxlength="40" placeholder="${esc(s.name)}"`,
      ),
    ) +
      field(
        t("Минимум, %", "Minimum, %"),
        num("lo", p.min ?? (soft ? 10 : 0), soft ? 10 : 0, 99),
      ) +
      field(t("Максимум, %", "Maximum, %"), num("hi", p.max ?? 100, 1, 100)) +
      field(
        t("Позиция в списке", "List position"),
        num(
          "pos",
          state.screens.findIndex((x) => x.id === id) + 1,
          1,
          state.screens.length,
        ),
      ) +
      (soft
        ? field(
            t("Программное затемнение", "Software dimming"),
            ck("allow", Object.hasOwn(cfg().shades, id)),
          )
        : "") +
      `<small>${esc(s.name)} · ${s.rect[2] - s.rect[0]} × ${s.rect[3] - s.rect[1]}</small>`,
    () => {
      let min = +$("#lo").value,
        max = +$("#hi").value;
      if (min >= max) {
        notice(
          t(
            "Минимум должен быть ниже максимума",
            "Minimum must be below maximum",
          ),
        );
        return false;
      }
      const ids = state.screens.map((s) => s.id).filter((k) => k !== id);
      ids.splice(+$("#pos").value - 1, 0, id);
      send("device", { id, name: $("#alias").value, min, max });
      send("order", { ids });
      if (soft) send("consent", { id, on: $("#allow").checked });
    },
  );
}
function editRule(
  r = {
    id: "",
    days: 127,
    minute: 480,
    enabled: true,
    sun: "",
    offset: 0,
    profile: cfg().profiles[0]?.id,
  },
) {
  const solar = !!opt().city.trim();
  modal(
    r.id ? t("Изменить правило", "Edit rule") : t("Новое правило", "New rule"),
    field(
      t("Событие", "Event"),
      select(
        "sun",
        [
          ["", t("Время", "Time")],
          ...(solar
            ? [
                ["sunrise", t("Рассвет", "Sunrise")],
                ["sunset", t("Закат", "Sunset")],
              ]
            : []),
        ],
        r.sun,
      ),
      solar
        ? opt().city
        : t(
            "Для рассвета и заката выберите город в настройках.",
            "Choose a city in settings to use sunrise and sunset.",
          ),
    ) +
      field(
        t("Время", "Time"),
        input("time", fmt(r.minute), 'type="time" required'),
      ) +
      field(
        t("Смещение от солнца, мин", "Solar offset, minutes"),
        num("offset", r.offset || 0, -720, 720),
      ) +
      field(
        t("Профиль", "Profile"),
        select("profile", profileChoices(), r.profile),
      ) +
      `<div class="days">${days()
        .map(
          (d, i) =>
            `<label>${ck("day" + i, !!(r.days & (1 << i)))}${d}</label>`,
        )
        .join("")}</div>` +
      field(t("Включено", "Enabled"), ck("enabled", r.enabled)),
    () => {
      const mask = days().reduce(
        (n, _, i) => n | ($("#day" + i).checked ? 1 << i : 0),
        0,
      );
      if (!mask) {
        notice(t("Выберите день недели", "Choose a weekday"));
        return false;
      }
      const [h, m] = $("#time").value.split(":").map(Number);
      send("rule_save", {
        rule: {
          id: r.id,
          days: mask,
          minute: h * 60 + m,
          enabled: $("#enabled").checked,
          profile: $("#profile").value,
          sun: $("#sun").value,
          offset: +$("#offset").value,
        },
      });
    },
  );
}
