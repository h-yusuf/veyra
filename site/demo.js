const gallery = document.querySelector('.module-gallery');
const list = gallery.querySelector('.module-list');
const tabs = [...list.querySelectorAll('a')];
const panels = tabs.map(tab => document.getElementById(tab.hash.slice(1)));

list.setAttribute('role', 'tablist');
gallery.classList.add('is-interactive');

tabs.forEach((tab, index) => {
  const panel = panels[index];
  tab.id = `tab-${panel.id}`;
  tab.setAttribute('role', 'tab');
  tab.setAttribute('aria-controls', panel.id);
  panel.setAttribute('role', 'tabpanel');
  panel.setAttribute('aria-labelledby', tab.id);
  panel.tabIndex = 0;
});

function select(index, moveFocus = false) {
  tabs.forEach((tab, position) => {
    const active = position === index;
    tab.setAttribute('aria-selected', active);
    tab.tabIndex = active ? 0 : -1;
    panels[position].hidden = !active;
  });
  if (moveFocus) tabs[index].focus();
}

list.addEventListener('click', event => {
  const index = tabs.indexOf(event.target.closest('[role="tab"]'));
  if (index === -1) return;
  event.preventDefault();
  select(index);
});

list.addEventListener('keydown', event => {
  const index = tabs.indexOf(event.target);
  if (index === -1) return;
  const offsets = {
    ArrowLeft: (index - 1 + tabs.length) % tabs.length,
    ArrowRight: (index + 1) % tabs.length,
    Home: 0,
    End: tabs.length - 1,
  };
  if (!Object.hasOwn(offsets, event.key)) return;
  event.preventDefault();
  select(offsets[event.key], true);
});

select(Math.max(0, tabs.findIndex(tab => tab.hash === location.hash)));
