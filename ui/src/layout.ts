import { byId, esc } from './dom';
import { t, tf } from './i18n';
import { state } from './store';
import { send } from './bridge';
import { toast } from './toast';
import { focusBookmark, restoreFocus } from './focus';

export function renderLayout(): void {
  if (!state) return;
  const sl = byId('snapList');
  const focus = focusBookmark(sl);
  const snaps = state.snapshots || [];
  sl.innerHTML = snaps.length ? '' : `<div class="card"><div class="s">${esc(t('尚无快照'))}</div></div>`;
  snaps
    .slice()
    .reverse()
    .forEach((sn) => {
      const div = document.createElement('div');
      div.className = 'card';
      div.dataset.rowId = sn.id;
      div.innerHTML = `<div class="l"><div><div class="t">${esc(sn.name)}</div><div class="s">${esc(sn.date)} · ${esc(tf('{0} 个栅栏', sn.fenceCount))}</div></div></div>
        <div class="actions"><button data-act="restore">${esc(t('恢复'))}</button><button class="iconbtn" title="${esc(t('删除'))}" data-act="del">&#xE74D;</button></div>`;
      const restore = div.querySelector<HTMLButtonElement>('[data-act=restore]')!;
      restore.onclick = () => send({ type: 'action', name: 'restoreSnapshot', id: sn.id });
      const del = div.querySelector<HTMLButtonElement>('[data-act=del]')!;
      del.onclick = () => send({ type: 'action', name: 'deleteSnapshot', id: sn.id });
      restore.setAttribute('aria-label', t('恢复快照：') + sn.name);
      del.setAttribute('aria-label', t('删除快照：') + sn.name);
      sl.appendChild(div);
    });
  restoreFocus(sl, focus, 'snapName');
  const mons = state.monitors || [];
  byId('swapHeading').style.display = mons.length >= 2 ? '' : 'none';
  byId('swapCard').style.display = mons.length >= 2 ? '' : 'none';
  const opts = mons.map((m) => `<option value="${esc(m.id)}">${esc(m.label)}</option>`).join('');
  const a = byId<HTMLSelectElement>('swapA');
  const b = byId<HTMLSelectElement>('swapB');
  if (a.innerHTML !== opts) {
    a.innerHTML = opts;
    b.innerHTML = opts;
    if (mons.length >= 2) b.selectedIndex = 1;
  }
  const bl = byId('backupList');
  const backupFocus = focusBookmark(bl);
  const backups = state.backups || [];
  bl.innerHTML = backups.length
    ? ''
    : `<div class="card"><div class="s">${esc(t('尚无每日备份'))}</div></div>`;
  backups.forEach((bk) => {
    const div = document.createElement('div');
    div.className = 'card';
    div.dataset.rowId = bk.path;
    div.innerHTML = `<div class="l"><div><div class="t">${esc(bk.name)}</div><div class="s">${esc(t('每日自动备份'))}</div></div></div>
        <div class="actions"><button data-act="restore">${esc(t('恢复'))}</button></div>`;
    const restore = div.querySelector<HTMLButtonElement>('[data-act=restore]')!;
    restore.onclick = () => send({ type: 'action', name: 'restoreBackup', path: bk.path });
    restore.setAttribute('aria-label', t('恢复备份：') + bk.name);
    bl.appendChild(div);
  });
  restoreFocus(bl, backupFocus, 'snapName');
}

export function initLayout(): void {
  byId('snapSave').onclick = () => {
    const input = byId<HTMLInputElement>('snapName');
    send({ type: 'action', name: 'saveSnapshot', snapshotName: input.value });
    input.value = '';
  };
  byId('cfgExport').onclick = () => send({ type: 'action', name: 'exportConfig' });
  byId('cfgImport').onclick = () => send({ type: 'action', name: 'importConfig' });
  byId('swapDo').onclick = () => {
    const a = byId<HTMLSelectElement>('swapA').value;
    const b = byId<HTMLSelectElement>('swapB').value;
    if (a && b && a !== b) send({ type: 'action', name: 'swapMonitors', a, b });
    else toast(t('请选择两个不同的显示器'), true);
  };
  byId('openCfg').onclick = () => send({ type: 'action', name: 'openConfigFolder' });
}
