import { all, byId, esc } from './dom';
import { t, tf } from './i18n';
import { state } from './store';
import { send } from './bridge';
import { toast } from './toast';
import { focusBookmark, restoreFocus } from './focus';
import { CATS, WEEKDAYS, condLabel, targetLabel } from './labels';
import type { Cond, Rule } from './types';

const openRuleForm = (): void => {
  (byId('nrPanel') as HTMLDetailsElement).open = true;
};

let rulesShown = false;

export function renderRules(): void {
  if (!state) return;
  const list = byId('ruleList');
  const focus = focusBookmark(list);
  list.innerHTML = '';
  const rules = state.rules.list;
  if (!rulesShown) {
    rulesShown = true;
    if (!rules.length) openRuleForm();
  }
  if (!rules.length) {
    list.innerHTML = `<div class="card"><div class="s">${esc(t('尚未添加规则'))}</div></div>`;
  }
  rules.forEach((r, i) => {
    const div = document.createElement('div');
    div.className = 'card rule' + (r.enabled ? '' : ' disabled');
    div.dataset.rowId = r.id;
    div.innerHTML = `<div class="row"><div class="text"><div class="t">${esc(r.name)}</div><div class="conds">${r.allOf
      .map(condLabel)
      .map(esc)
      .join(t('，且 '))} ${esc(tf('→ 放入{0}', targetLabel(r.target)))}</div></div>
        <div class="actions"><button class="iconbtn" title="${esc(t('上移'))}" data-act="up" ${i === 0 ? 'disabled' : ''}>&#xE70E;</button><button class="iconbtn" title="${esc(t('下移'))}" data-act="down" ${i === rules.length - 1 ? 'disabled' : ''}>&#xE70D;</button><div class="toggle ${r.enabled ? 'on' : ''}" role="switch" tabindex="0" aria-checked="${r.enabled}" data-act="toggle"></div><button class="iconbtn" title="${esc(t('删除'))}" data-act="del">&#xE74D;</button></div></div>`;
    div.querySelectorAll<HTMLElement>('[data-act]').forEach((b) => {
      const labels: Record<string, string> = {
        up: t('上移'),
        down: t('下移'),
        toggle: t('启用规则'),
        del: t('删除规则'),
      };
      const act = b.dataset.act || '';
      b.setAttribute('aria-label', tf('{0}：{1}', labels[act], r.name));
      b.onclick = () => {
        if (act === 'toggle') r.enabled = !r.enabled;
        if (act === 'del') rules.splice(i, 1);
        if (act === 'up' && i > 0) rules.splice(i - 1, 0, rules.splice(i, 1)[0]);
        if (act === 'down' && i < rules.length - 1) rules.splice(i + 1, 0, rules.splice(i, 1)[0]);
        send({ type: 'setRules', rules: state!.rules });
        renderRules();
      };
      if (b.classList.contains('toggle')) keyToggleSafe(b);
    });
    list.appendChild(div);
  });
  restoreFocus(list, focus, 'nrName', openRuleForm);
  const tgt = byId<HTMLSelectElement>('nrTarget');
  const selected = tgt.value;
  const options = state.fences
    .filter((f) => f.kind !== 'portal')
    .map((f) => `<option value="${esc(f.id)}">${esc(f.title)}</option>`)
    .join('');
  if (tgt.innerHTML !== options) {
    tgt.innerHTML = options;
    if ([...tgt.options].some((o) => o.value === selected)) tgt.value = selected;
  }
  const cats = byId('nrCats');
  if (!cats.children.length) {
    cats.innerHTML = CATS()
      .map(([k, l]) => `<label><input type="checkbox" value="${k}">${l}</label>`)
      .join('');
  }
}

function keyToggleSafe(el: HTMLElement): void {
  el.onkeydown = (e) => {
    if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      el.click();
    }
  };
}

export function updateKind(): void {
  const k = byId<HTMLSelectElement>('nrKind').value;
  const noValue = ['type', 'folders', 'files', 'plain', 'time', 'weekday', 'size', 'idle'];
  byId('nrValueWrap').style.display = noValue.includes(k) ? 'none' : '';
  byId('nrCats').style.display = k === 'type' ? '' : 'none';
  byId('nrTime').style.display = k === 'time' ? '' : 'none';
  byId('nrWeek').style.display = k === 'weekday' ? '' : 'none';
  byId('nrSize').style.display = k === 'size' ? '' : 'none';
  byId('nrIdle').style.display = k === 'idle' ? '' : 'none';
  const ph: Record<string, string> = {
    ext: 'png, jpg',
    contains: t('示例\x04截图'),
    notContains: t('示例\x04备份'),
    startsWith: 'IMG_',
    endsWith: '_final',
    exact: 'todo.txt, notes.md',
    glob: '*.png',
    target: 'steam',
  };
  (byId('nrValue') as HTMLInputElement).placeholder = ph[k] || '';
  const wk = byId('nrWeek');
  if (!wk.children.length) {
    wk.innerHTML = WEEKDAYS()
      .map(([v, l]) => `<label><input type="checkbox" value="${v}">${l}</label>`)
      .join('');
  }
}

const toMin = (hhmm: string): number => {
  const [h, m] = (hhmm || '0:0').split(':').map(Number);
  return (h * 60 + (m || 0)) % 1440;
};

// A v4 UUID by hand: the page is a data: URL, not a secure context, so crypto.randomUUID is missing.
const newId = (): string => {
  const b = crypto.getRandomValues(new Uint8Array(16));
  b[6] = (b[6] & 15) | 64;
  b[8] = (b[8] & 63) | 128;
  const h = [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
};

function ruleError(text: string, id: string): void {
  toast(text, true);
  openRuleForm();
  document.getElementById(id)?.focus();
}

function addRule(): void {
  if (!state) return;
  const target = byId<HTMLSelectElement>('nrTarget').value;
  if (!target) return ruleError(t('没有可用的目标栅栏'), 'nrTarget');
  const kind = byId<HTMLSelectElement>('nrKind').value;
  const value = byId<HTMLInputElement>('nrValue').value.trim();
  let cond: Cond;
  let cls = 'custom';
  const split = (v: string): string[] =>
    v
      .split(/[,，]+/)
      .map((x) => x.trim())
      .filter(Boolean);
  if (kind === 'type') {
    const sel = all<HTMLInputElement>('#nrCats input:checked').map((i) => i.value);
    if (!sel.length) return ruleError(t('请选择至少一种类型'), 'nrKind');
    cond = { cond: 'type', value: sel };
    cls = 'type';
  } else if (kind === 'ext') {
    const extensions = value
      .split(/[,，\s]+/)
      .map((x) => x.replace(/^\./, ''))
      .filter(Boolean);
    if (!extensions.length) return ruleError(t('请输入扩展名'), 'nrValue');
    cond = { cond: 'ext', value: extensions };
    cls = 'type';
  } else if (['contains', 'notContains', 'startsWith', 'endsWith'].includes(kind)) {
    if (!value) return ruleError(t('请输入关键字'), 'nrValue');
    cond = { cond: 'name', value: { op: kind, value } };
    cls = 'name';
  } else if (kind === 'exact') {
    const names = split(value);
    if (!names.length) return ruleError(t('请输入完整文件名'), 'nrValue');
    cond = { cond: 'exactName', value: names };
    cls = 'name';
  } else if (kind === 'glob') {
    if (!value) return ruleError(t('请输入通配符'), 'nrValue');
    cond = { cond: 'glob', value };
    cls = 'name';
  } else if (kind === 'target') {
    if (!value) return ruleError(t('请输入目标路径中的关键字'), 'nrValue');
    cond = { cond: 'shortcutTarget', value: { op: 'contains', value } };
    cls = 'target';
  } else if (kind === 'time') {
    const from = byId<HTMLInputElement>('nrFrom');
    const to = byId<HTMLInputElement>('nrTo');
    if (!from.value || !from.validity.valid) return ruleError(t('请输入开始时间'), 'nrFrom');
    if (!to.value || !to.validity.valid) return ruleError(t('请输入结束时间'), 'nrTo');
    // Snake case like the core's Cond::CreatedTime: camelCase fields fail the whole setRules.
    cond = { cond: 'createdTime', value: { from_min: toMin(from.value), to_min: toMin(to.value) } };
    cls = 'time';
  } else if (kind === 'weekday') {
    const days = all<HTMLInputElement>('#nrWeek input:checked').map((i) => Number(i.value));
    if (!days.length) return ruleError(t('请选择至少一天'), 'nrKind');
    cond = { cond: 'createdWeekday', value: days };
    cls = 'time';
  } else if (kind === 'size') {
    const from = byId<HTMLInputElement>('nrMin').value.trim();
    const to = byId<HTMLInputElement>('nrMax').value.trim();
    if (!from && !to) return ruleError(t('请填写大小范围'), 'nrMin');
    const min = from ? Number(from) : null;
    const max = to ? Number(to) : null;
    if (from && (!Number.isFinite(min) || (min as number) < 0)) {
      return ruleError(t('最小大小必须是大于或等于 0 的数字'), 'nrMin');
    }
    if (to && (!Number.isFinite(max) || (max as number) < 0)) {
      return ruleError(t('最大大小必须是大于或等于 0 的数字'), 'nrMax');
    }
    if (min != null && max != null && min > max) {
      return ruleError(t('最大大小不能小于最小大小'), 'nrMax');
    }
    cond = { cond: 'sizeMb', value: { min, max } };
  } else if (kind === 'idle') {
    const days = Number(byId<HTMLInputElement>('nrIdleDays').value);
    if (!Number.isFinite(days) || days < 1) return ruleError(t('请输入闲置天数'), 'nrIdleDays');
    cond = { cond: 'idleDays', value: { min: Math.floor(days) } };
    cls = 'time';
  } else if (kind === 'files') {
    cond = { cond: 'filesOnly', value: null };
  } else if (kind === 'plain') {
    cond = { cond: 'plainFiles', value: null };
  } else {
    cond = { cond: 'foldersOnly', value: null };
  }
  const fence = state.fences.find((f) => f.id === target);
  // An unnamed rule is called after its condition, so the list does not fill with identical names.
  const name = byId<HTMLInputElement>('nrName').value.trim() || condLabel(cond);
  // Rules match in list order: at the end, the new rule would sit behind the broad first-run
  // ones ("Files and documents") and rarely fire. A plain-files rule is the catch-all that
  // takes what the rules before it leave, so it goes last.
  const rule: Rule = {
    id: newId(),
    name,
    enabled: true,
    target: fence && fence.kind === 'inbox' ? 'inbox' : { fence: target },
    allOf: [cond],
    priorityClass: cls,
  };
  if (kind === 'plain') state.rules.list.push(rule);
  else state.rules.list.unshift(rule);
  send({ type: 'setRules', rules: state.rules });
  renderRules();
  toast(t('已添加规则'));
  byId<HTMLInputElement>('nrName').value = '';
  byId<HTMLInputElement>('nrValue').value = '';
}

export function initRules(): void {
  byId('nrKind').onchange = updateKind;
  byId('nrAdd').onclick = addRule;
  byId('applyRules').onclick = () => send({ type: 'action', name: 'applyRules' });
  all<HTMLButtonElement>('#templates [data-template]').forEach((b) => {
    b.onclick = () => send({ type: 'action', name: 'addTemplate', template: b.dataset.template });
  });
}
