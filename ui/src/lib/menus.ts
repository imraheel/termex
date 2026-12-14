// Native context menus (right-click) built with Tauri's menu API.
import { Menu, MenuItem, PredefinedMenuItem, Submenu } from '@tauri-apps/api/menu';

export type MenuSpec =
  | 'separator'
  | { text: string; action?: () => void; enabled?: boolean; accelerator?: string; checked?: boolean }
  | { text: string; items: MenuSpec[] };

async function build(spec: MenuSpec): Promise<MenuItem | PredefinedMenuItem | Submenu> {
  if (spec === 'separator') return PredefinedMenuItem.new({ item: 'Separator' });
  if ('items' in spec) {
    return Submenu.new({ text: spec.text, items: await Promise.all(spec.items.map(build)) });
  }
  return MenuItem.new({
    text: spec.checked ? `✓ ${spec.text}` : spec.text,
    enabled: spec.enabled ?? true,
    accelerator: spec.accelerator,
    action: spec.action ? () => spec.action!() : undefined,
  });
}

export async function popupMenu(items: MenuSpec[]) {
  const menu = await Menu.new({ items: await Promise.all(items.map(build)) });
  await menu.popup();
}
