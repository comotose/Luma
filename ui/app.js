"use strict";
const $ = (q) => document.querySelector(q);
let state,
  page = "screens",
  dirty = false,
  drag = false,
  saveDialog,
  timer,
  importOpen = false;
const t = (ru, en) => (state?.en ? en : ru);
const esc = (v) =>
  String(v ?? "").replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ],
  );
const send = (op, args = {}) =>
  window.ipc.postMessage(JSON.stringify({ op, ...args }));
const cfg = () => state.config,
  opt = () => cfg().options;
const name = (s) =>
  cfg().devices[s.id]?.name ||
  (state.en ? s.name.replace(/^Ноутбук/, "Laptop") : s.name);
const days = () =>
  state.en
    ? ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    : ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
const pages = () => ({
  screens: t("Экраны", "Displays"),
  profiles: t("Профили", "Profiles"),
  schedule: t("Расписание", "Schedule"),
  conditions: t("Условия", "Conditions"),
  settings: t("Настройки", "Settings"),
});
const btn = (a, text, id = "", cls = "") =>
  `<button type="button" class="${cls}" data-act="${a}" data-id="${esc(id)}">${esc(text)}</button>`;
const selectOptions = (choices, value) =>
  choices
    .map(
      ([id, n]) =>
        `<option value="${esc(id)}" ${id === value ? "selected" : ""}>${esc(n)}</option>`,
    )
    .join("");
const select = (id, choices, value) =>
  `<select id="${id}">${selectOptions(choices, value)}</select>`;
const ck = (id, v) =>
  `<input type="checkbox" id="${id}" ${v ? "checked" : ""}>`;
const input = (id, value, attrs = "") =>
  `<input id="${id}" value="${esc(value)}" ${attrs}>`;
const field = (label, control, hint = "") =>
  `<label class="setting"><span><strong>${esc(label)}</strong>${hint ? `<small>${esc(hint)}</small>` : ""}</span>${control}</label>`;
const group = (label, body) =>
  `<section class="section"><h2>${esc(label)}</h2><div class="group">${body}</div></section>`;
const profileChoices = () => cfg().profiles.map((p) => [p.id, p.name]);
const displayChoices = () => [
  ["", t("Все экраны", "All displays")],
  ...state.screens.map((s) => [s.id, name(s)]),
];
const fmt = (m) =>
  [Math.floor(m / 60), m % 60].map((v) => String(v).padStart(2, "0")).join(":");
const ruleTime = (r) =>
  r.sun
    ? `${r.sun === "sunrise" ? t("Рассвет", "Sunrise") : t("Закат", "Sunset")}${r.offset ? ` ${r.offset > 0 ? "+" : ""}${r.offset} ${t("мин", "min")}` : ""}`
    : fmt(r.minute);
function notice(msg) {
  clearTimeout(timer);
  $("#notice").textContent = msg;
  $("#notice").hidden = !msg;
  if (msg) timer = setTimeout(() => ($("#notice").hidden = true), 6000);
}
function range(id, v, min, max, n) {
  // The thumb travels across the track width minus its 16 px diameter.
  // Reserve the unavailable portion without stretching a device's scale.
  const inset = (pct) => `calc(${pct}% - ${(16 * pct) / 100}px)`;
  return `<div class="brightness-track" style="--fill:${v}%;--left:${inset(min)};--right:${inset(100 - max)}"><input type="range" data-range="${esc(id)}" aria-label="${esc(n)}" min="${min}" max="${max}" value="${v}"></div>`;
}
function profileSelect() {
  return `<select data-profile aria-label="${t("Профиль", "Profile")}">${selectOptions([["", t("Вручную", "Manual")], ...profileChoices()], state.active)}</select>`;
}
function card(s, quick) {
  const p = cfg().devices[s.id] || {},
    soft = s.mode === "Затемнение",
    available = !soft || Object.hasOwn(cfg().shades, s.id);
  const description = soft
    ? t("Программное затемнение", "Software dimming")
    : s.mode === "WMI"
      ? t("Встроенная панель · WMI", "Built-in panel · WMI")
      : "DDC/CI";
  return `<article class="screen"><div class="screen-name" title="${esc(name(s))}"><strong>${esc(name(s))}</strong>${quick ? "" : `<small>${description}</small>`}</div>${available ? `${range(s.id, s.value, Math.max(soft ? 10 : 0, p.min ?? 0), p.max ?? 100, name(s))}<output>${s.value}%</output>` : `<div class="consent">${btn("consent", t("Включить затемнение", "Enable dimming"), s.id)}</div>`}${quick ? "" : `<button type="button" class="icon" data-act="device" data-id="${esc(s.id)}" aria-label="${esc(t("Настроить ", "Configure ") + name(s))}">···</button>`}</article>`;
}
function cards(quick) {
  return `<div class="${quick ? "quick-list" : "group screen-list"}">${state.screens.map((s) => card(s, quick)).join("") || `<p>${state.scanning ? t("Поиск экранов…", "Detecting displays…") : t("Нет подключённых экранов", "No connected displays")}</p>`}</div>`;
}
function master() {
  const available = state.screens.filter(
    (s) => s.mode !== "Затемнение" || Object.hasOwn(cfg().shades, s.id),
  );
  const avg =
    state.masterTarget ??
    Math.round(
      available.reduce((a, s) => a + s.value, 0) / (available.length || 1),
    );
  return `<div class="master"><strong>${t("Общая яркость", "All displays")}</strong>${range("*", avg, 0, 100, t("Общая яркость", "All displays"))}<output>${avg}%</output></div>`;
}
function displayPage() {
  return `${master()}<div class="sectionhead"><h2>${t("Мои экраны", "My displays")}</h2>${profileSelect()}</div>${cards(false)}`;
}
function profilesPage() {
  return `<div class="stack">${
    cfg()
      .profiles.map(
        (p) =>
          `<article class="entry"><div><strong>${esc(p.name)}</strong><small>${Object.entries(
            p.levels,
          )
            .map(
              ([id, v]) =>
                `${esc(name(state.screens.find((s) => s.id === id) || { id, name: id.split("\\")[1] || id }))} ${v}%`,
            )
            .join(
              " · ",
            )}</small></div>${btn("apply", t("Применить", "Apply"), p.id)}${btn("delete-profile", "×", p.id, "icon")}</article>`,
      )
      .join("") ||
    `<p>${t("Сохраните текущие уровни в профиль.", "Save the current levels as a profile.")}</p>`
  }</div>`;
}
function schedulePage() {
  return (
    group(
      t("Работа по расписанию", "Scheduled profiles"),
      field(
        t("Включить расписание", "Enable schedule"),
        ck("schedule", cfg().schedule),
        state.next
          ? `${t("Далее", "Next")} · ${state.next}`
          : t("Время компьютера", "Computer local time"),
      ),
    ) +
    `<div class="sectionhead"><h2>${t("Правила", "Rules")}</h2></div><div class="stack">${
      cfg()
        .rules.map(
          (r) =>
            `<article class="entry"><time>${ruleTime(r)}</time><div><strong>${esc(cfg().profiles.find((p) => p.id === r.profile)?.name || "")}</strong><small>${r.enabled ? "" : t("Пауза · ", "Paused · ")}${
              r.days === 127
                ? t("Каждый день", "Every day")
                : days()
                    .filter((_, i) => r.days & (1 << i))
                    .join(" · ")
            }</small></div>${btn("rule", t("Изменить", "Edit"), r.id)}${btn("delete-rule", "×", r.id, "icon")}</article>`,
        )
        .join("") ||
      `<p>${t("Добавьте время или привяжите профиль к рассвету и закату.", "Add a time or schedule a profile at sunrise or sunset.")}</p>`
    }</div>`
  );
}
const narrowWindow = matchMedia("(max-width: 670px)");
let sidebarChoice = localStorage.getItem("luma-sidebar");
const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)");
function syncSidebar() {
  const collapsed =
    sidebarChoice === null ? narrowWindow.matches : sidebarChoice === "compact";
  document.body.classList.toggle("compact", collapsed);
  const toggle = $("#navToggle");
  toggle.setAttribute("aria-expanded", String(!collapsed));
  toggle.title = toggle.ariaLabel = collapsed
    ? t("Развернуть меню", "Expand menu")
    : t("Свернуть меню", "Collapse menu");
}
narrowWindow.addEventListener("change", syncSidebar);
function goToPage(next) {
  const changed = page !== next;
  if (changed) dirty = false;
  page = next;
  render();
  if (changed && !reduceMotion.matches)
    $("#content").animate(
      [
        { opacity: 0.3, transform: "translateY(6px)" },
        { opacity: 1, transform: "none" },
      ],
      { duration: 180, easing: "ease-out" },
    );
  $("main").scrollTop = 0;
}
function render() {
  if (!state) return;
  const html = document.documentElement;
  html.lang = state.en ? "en" : "ru";
  html.dataset.theme = cfg().theme;
  document.body.classList.toggle("quick", state.quick);
  if (state.quick) {
    $("#quick").innerHTML =
      `<div class="quickhead"><b class="brand"><i class="logo">☼</i>Luma</b>${profileSelect()}</div>${cards(true)}<div class="quickfoot">${master()}${btn("full", "⚙", "", "gear")}</div>`;
    $(".gear").ariaLabel = t("Открыть Luma", "Open Luma");
    return;
  }
  syncSidebar();
  const link = $("#repoLink");
  link.textContent = t("Репозиторий GitHub ↗", "GitHub repository ↗");
  link.href = opt().repository
    ? "https://github.com/" + opt().repository
    : "#repo";
  link.title =
    opt().repository ||
    t("Указать репозиторий в настройках", "Set repository in settings");
  $("nav").ariaLabel = t("Разделы", "Navigation");
  $("#editor [data-close]").ariaLabel = t("Закрыть", "Close");
  const icons = {
    screens: "▣",
    profiles: "▤",
    schedule: "◷",
    conditions: "☷",
    settings: "⚙",
  };
  $("nav").innerHTML = Object.entries(pages())
    .map(
      ([k, v]) =>
        `<button data-page="${k}" title="${v}" aria-label="${v}" class="${k === page ? "active" : ""}"><i>${icons[k]}</i><span>${v}</span></button>`,
    )
    .join("");
  $("#heading").textContent = pages()[page];
  $("#trayStatus").textContent = state.condition
    ? state.condition.startsWith("lock:")
      ? t("Условие · Блокировка", "Condition · Locked")
      : t("Условие · Простой", "Condition · Idle")
    : t("В трее", "In system tray");
  $("#actions").innerHTML =
    page === "screens"
      ? btn("identify", t("Определить", "Identify")) +
        btn("refresh", t("Обновить", "Refresh"))
      : page === "profiles"
        ? btn("new-profile", t("+ Профиль", "+ Profile"), "", "primary")
        : page === "schedule" && cfg().profiles.length
          ? btn("rule", t("+ Правило", "+ Rule"), "", "primary")
          : "";
  if (dirty && $("#prefs") && (page === "settings" || page === "conditions"))
    return;
  $("#content").innerHTML = {
    screens: displayPage,
    profiles: profilesPage,
    schedule: schedulePage,
    conditions: conditionsPage,
    settings: settingsPage,
  }[page]();
  if (state.importing && !importOpen) {
    importOpen = true;
    showImport();
  }
}
window.receive = (s) => {
  const old = state;
  state = s;
  if (s.message && s.message !== old?.message) notice(s.message);
  if (s.update && s.update !== old?.update) notice(s.update);
  if (!s.importing) importOpen = false;
  if (drag) return;
  const focused = document.activeElement?.dataset.range;
  const root = $(s.quick ? "#quick" : "#content");
  const previous = new Map(
    [...root.querySelectorAll("[data-range]")].map((el) => [
      el.dataset.range,
      Number(el.value),
    ]),
  );
  render();
  if (!reduceMotion.matches && old?.quick === s.quick) {
    for (const el of root.querySelectorAll("[data-range]")) {
      const was = previous.get(el.dataset.range);
      if (was === undefined || was === +el.value) continue;
      const offset =
        ((was - el.value) * (el.clientWidth - 16)) / (el.max - el.min);
      el.parentNode.animate(
        [
          { "--thumb-offset": offset + "px", "--fill": was + "%" },
          { "--thumb-offset": "0px", "--fill": el.value + "%" },
        ],
        { duration: 150, easing: "ease-out" },
      );
    }
  }
  if (focused !== undefined)
    Array.from(
      $(s.quick ? "#quick" : "#content").querySelectorAll("[data-range]"),
    )
      .find((e) => e.dataset.range === focused)
      ?.focus({ preventScroll: true });
};
function modal(title, body, save, submit = t("Сохранить", "Save")) {
  $("#editorTitle").textContent = title;
  $("#fields").innerHTML = body;
  $("#editor button[type=submit]").textContent = submit;
  $("#editor footer [data-close]").textContent = t("Отмена", "Cancel");
  $("#dialog").showModal();
  saveDialog = save;
}
