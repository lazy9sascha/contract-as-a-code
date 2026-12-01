const filters = document.querySelector(".filters");
const buttons = [...filters.querySelectorAll("button")];
const entries = [...document.querySelectorAll("[data-entry]")];
const groups = [...document.querySelectorAll("[data-group]")];
const empty = document.querySelector("#empty");

function select(filter) {
  for (const button of buttons) {
    button.setAttribute("aria-pressed", String(button.dataset.filter === filter));
  }
  for (const entry of entries) {
    entry.hidden = filter !== "all" && entry.dataset.status !== filter;
  }
  for (const group of groups) {
    group.hidden = !group.querySelector("[data-entry]:not([hidden])");
  }
  empty.hidden = entries.some((entry) => !entry.hidden);
}

filters.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (button) select(button.dataset.filter);
});
select("all");
