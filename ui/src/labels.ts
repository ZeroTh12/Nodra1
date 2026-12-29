import { state } from './store';
import { t, tf } from './i18n';
import type { Cond, Fence } from './types';

export function CATS(): Array<[string, string]> {
  return [
    ['programs', t('程序')],
    ['shortcuts', t('快捷方式')],
    ['folders', t('文件夹')],
    ['documents', t('文档')],
    ['images', t('图片')],
    ['music', t('音乐')],
    ['video', t('视频')],
    ['archives', t('压缩包')],
    ['installers', t('安装包')],
  ];
}

export function WEEK(): string[] {
  return [t('周一'), t('周二'), t('周三'), t('周四'), t('周五'), t('周六'), t('周日')];
}

export function WEEKDAYS(): Array<[string, string]> {
  return [
    ['0', t('周一')],
    ['1', t('周二')],
    ['2', t('周三')],
    ['3', t('周四')],
    ['4', t('周五')],
    ['5', t('周六')],
    ['6', t('周日')],
  ];
}

function hm(minutes: number): string {
  return (
    String(Math.floor(minutes / 60)).padStart(2, '0') +
    ':' +
    String(minutes % 60).padStart(2, '0')
  );
}

const NAME_OPS: Record<string, (v: string) => string> = {
  contains: (v) => tf('名称包含“{0}”', v),
  notContains: (v) => tf('名称不包含“{0}”', v),
  startsWith: (v) => tf('名称开头是“{0}”', v),
  endsWith: (v) => tf('名称结尾是“{0}”', v),
  is: (v) => tf('名称等于“{0}”', v),
};

const TARGET_OPS: Record<string, (v: string) => string> = {
  contains: (v) => tf('快捷方式目标包含“{0}”', v),
  notContains: (v) => tf('快捷方式目标不包含“{0}”', v),
  startsWith: (v) => tf('快捷方式目标开头是“{0}”', v),
  endsWith: (v) => tf('快捷方式目标结尾是“{0}”', v),
  is: (v) => tf('快捷方式目标等于“{0}”', v),
};

export function condLabel(c: Cond): string {
  const v: any = c.value;
  switch (c.cond) {
    case 'type':
      return (
        t('类型：') +
        (v as string[]).map((x) => (CATS().find((k) => k[0] === x) || [x, x])[1]).join(t('、'))
      );
    case 'ext':
      return t('扩展名：') + (v as string[]).join(t('、'));
    case 'exactName':
      return t('名称为：') + (v as string[]).join(t('、'));
    case 'name':
      return (NAME_OPS[v.op] || NAME_OPS.contains)(v.value);
    case 'glob':
      return tf('匹配 {0}', v);
    case 'shortcutTarget':
      return (TARGET_OPS[v.op] || TARGET_OPS.contains)(v.value);
    case 'foldersOnly':
      return t('仅文件夹');
    case 'filesOnly':
      return t('仅文件');
    case 'plainFiles':
      return t('普通文件');
    case 'sizeMb':
      return v.min != null && v.max != null
        ? tf('大小 {0}–{1} MB', v.min, v.max)
        : v.min != null
          ? tf('大小 ≥ {0} MB', v.min)
          : v.max != null
            ? tf('大小 ≤ {0} MB', v.max)
            : t('大小');
    case 'createdTime':
      return tf('创建时间 {0}–{1}', hm(v.from_min), hm(v.to_min));
    case 'createdWeekday':
      return tf(
        '创建于{0}',
        (v as number[]).map((d) => WEEK()[d] || d).join(t('、')),
      );
    case 'origin':
      return t('来源：') + (v === 'publicDesktop' ? t('公共桌面') : t('用户桌面'));
    case 'idleDays':
      return tf('闲置 ≥ {0} 天', v.min);
    default:
      return c.cond;
  }
}

export function fenceOption(f: Fence): string {
  return (
    f.title +
    (f.kind === 'portal' ? t('（文件夹）') : f.kind === 'inbox' ? t('（桌面）') : '') +
    (f.host ? tf('（{0} 的标签页）', f.host) : '')
  );
}

export function inboxTitle(): string {
  const f = (state?.fences || []).find((x) => x.kind === 'inbox');
  return f ? f.title : t('桌面');
}

export function fenceTitle(id: string): string {
  const f = (state?.fences || []).find((x) => x.id === id);
  return !f ? t('已删除的栅栏') : f.kind === 'portal' ? inboxTitle() : f.title;
}

export function targetLabel(target: 'inbox' | { fence?: string }): string {
  return tf(
    '“{0}”',
    target === 'inbox' ? inboxTitle() : target && target.fence ? fenceTitle(target.fence) : '?',
  );
}
