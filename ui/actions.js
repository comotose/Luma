document.addEventListener("click", (e) => {
  if (e.target.closest("#repoLink")) {
    e.preventDefault();
    if (opt().repository) send("open_repository");
    else {
      goToPage("settings");
      $("#repo").focus();
    }
    return;
  }
  if (e.target.closest("#navToggle")) {
    sidebarChoice = document.body.classList.contains("compact")
      ? "expanded"
      : "compact";
    localStorage.setItem("luma-sidebar", sidebarChoice);
    syncSidebar();
    return;
  }
  const b = e.target.closest("button");
  if (!b) return;
  if (b.hasAttribute("data-close")) {
    $("#dialog").close();
    if (importOpen) send("import_cancel");
    return;
  }
  if (b.dataset.page) {
    goToPage(b.dataset.page);
    return;
  }
  const id = b.dataset.id;
  switch (b.dataset.act) {
    case "consent":
      modal(
        t("Программное затемнение", "Software dimming"),
        `<p>${t("У этого экрана недоступно управление подсветкой. Разрешить затемнение изображения для этого экрана?", "Hardware brightness is unavailable. Allow Luma to darken the desktop on this display?")}</p>`,
        () => send("consent", { id, on: true }),
        t("Разрешить", "Allow"),
      );
      break;
    case "device":
      device(id);
      break;
    case "new-profile":
      modal(
        t("Сохранить текущие уровни", "Save current brightness"),
        field(
          t("Имя профиля", "Profile name"),
          input("pname", "", "required maxlength=40"),
          t(
            "Существующее имя обновляет профиль.",
            "Using an existing name updates that profile.",
          ),
        ),
        () => send("profile_save", { name: $("#pname").value }),
      );
      break;
    case "apply":
      send("profile_apply", { id });
      break;
    case "delete-profile":
    case "delete-rule": {
      const profile = b.dataset.act === "delete-profile";
      modal(
        profile
          ? t("Удалить профиль?", "Delete profile?")
          : t("Удалить правило?", "Delete rule?"),
        `<p>${profile ? t("Связанные правила расписания будут удалены.", "Associated schedule rules will also be removed.") : t("Сам профиль сохранится.", "The profile will be kept.")}</p>`,
        () => send(profile ? "profile_remove" : "rule_remove", { id }),
        t("Удалить", "Delete"),
      );
      break;
    }
    case "rule":
      editRule(cfg().rules.find((r) => r.id === id));
      break;
    case "refresh":
    case "identify":
    case "export":
      send(b.dataset.act);
      break;
    case "import":
      dirty = false;
      send("import_open");
      break;
    case "updates":
      send("update_check");
      break;
    case "full":
      page = "settings";
      dirty = false;
      send("full");
      break;
  }
});
document.addEventListener("input", (e) => {
  if (e.target.closest("#prefs")) dirty = true;
  const el = e.target;
  if (!el.matches("[data-range]")) return;
  el.parentNode.style.setProperty("--fill", el.value + "%");
  const out = el.closest(".master, .screen").querySelector("output");
  if (out) out.textContent = el.value + "%";
});
document.addEventListener("pointerdown", (e) => {
  if (e.target.matches("[data-range]")) drag = true;
});
document.addEventListener("pointerup", () => (drag = false));
document.addEventListener("pointercancel", () => {
  drag = false;
  render();
});
document.addEventListener("change", (e) => {
  const el = e.target;
  if (el.matches("[data-range]")) {
    const id = el.dataset.range;
    if (id === "*") send("all", { value: +el.value });
    else send("set", { id, value: +el.value });
  }
  if (el.matches("[data-profile]")) {
    if (el.value) send("profile_apply", { id: el.value });
    else send("manual");
  }
  if (el.id === "schedule") send("schedule", { on: el.checked });
  if (el.id === "cityPreset" && el.value !== "") {
    const city = cities[+el.value];
    $("#city").value = city[state.en ? 1 : 0];
    $("#lat").value = city[2];
    $("#lon").value = city[3];
  }
});
document.addEventListener("keydown", (e) => {
  if (e.target.matches("[data-key]")) {
    if (["Tab", "Escape"].includes(e.key)) return;
    e.preventDefault();
    const mods = [
      e.ctrlKey ? "Ctrl" : "",
      e.altKey ? "Alt" : "",
      e.shiftKey ? "Shift" : "",
      e.metaKey ? "Super" : "",
    ].filter(Boolean);
    if (mods.length && !/^(Control|Alt|Shift|Meta)/.test(e.code)) {
      e.target.value = [...mods, e.code].join("+");
      dirty = true;
    }
  } else if (e.key === "Escape" && !$("#dialog").open && state?.quick) {
    send("hide");
  }
});
$("#dialog").addEventListener("cancel", () => {
  if (importOpen) send("import_cancel");
});
document.addEventListener("submit", (e) => {
  e.preventDefault();
  if (e.target.id === "editor") {
    if (saveDialog?.() !== false) $("#dialog").close();
    return;
  }
  if (e.target.id === "prefs") savePreferences();
});
send("ready");
