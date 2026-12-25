// The names of the shared icons (#537). ADR 0017 §2 orders the sources: a symbol of the Windows font
// when one fits, a drawing otherwise. Each symbol is a code point of Segoe Fluent Icons; a second one
// is drawn over the first, in the inverse color (the severities of an InfoBar).

/** In every build. */
export const SYMBOLS = {
  'chevron-down': '\uE70D', // ChevronDown
  'chevron-up': '\uE70E', // ChevronUp
  checkmark: '\uE73E', // CheckMark
  dismiss: '\uE711', // Cancel
  more: '\uE712', // More
  navigation: '\uE700', // GlobalNavButton
  info: '\uF136\uF13F', // StatusCircleOuter under StatusCircleInfo
  success: '\uF136\uF13E', // StatusCircleOuter under StatusCircleCheckmark
  caution: '\uF136\uF13C', // StatusCircleOuter under StatusCircleExclamation
  critical: '\uF136\uF13D', // StatusCircleOuter under StatusCircleErrorX
  'info-outline': '\uE946', // Info
  power: '\uE7E8', // PowerButton
  cup: '\uEC32', // Cafe
  settings: '\uE713', // Settings
  monitor: '\uE7F4', // TVMonitor
  lightbulb: '\uE82F', // ToolTip
  clock: '\uE917', // Clock
  pause: '\uE769', // Pause
  globe: '\uE774', // Globe
  notification: '\uE7E7', // ActionCenterNotification
  code: '\uE943', // Code
  diagnostic: '\uE9D9', // Diagnostic
  sync: '\uE895', // Sync
  restore: '\uE777', // UpdateRestore
} as const;

/** For exploratory pages and the harness, left out of stable builds. */
export const EXPLORATORY_SYMBOLS = {
  plus: '\uE710', // Add
  'chevron-right': '\uE76C', // ChevronRight
  gripper: '\uE784', // GripperBarVertical
  help: '\uE9CE', // Unknown
  'bulleted-list': '\uE8FD', // BulletedList
  'processor-chip': '\uE950', // Component
  palette: '\uE790', // Color
  thermometer: '\uE9CA', // Frigid
  sun: '\uE706', // Brightness
  'area-chart': '\uE9D2', // AreaChart
  'permissions-key': '\uE8D7', // Permissions
  'warning-triangle': '\uE7BA', // Warning
  modules: '\uE74C', // OEM
  shield: '\uEA18', // Shield
  'hard-drive': '\uEDA2', // HardDrive
} as const;

/** Drawings without a fitting symbol, for exploratory pages: src/icons/<name>.svg and its variable
 *  --icon-<name> in src/styles/exploratory-icons.css. Left out of stable builds. */
export const EXPLORATORY_DRAWINGS = ['fan', 'curve-graph', 'curve-mix', 'sensor-mix', 'sensor-average'] as const;

export type IconName = keyof typeof SYMBOLS | keyof typeof EXPLORATORY_SYMBOLS | (typeof EXPLORATORY_DRAWINGS)[number];

/** The icons that show an inline direction: a right-to-left page mirrors them (ADR 0043 §4).
 *  The font also has a mirrored notification bubble and question mark; neither shows a direction.
 *  All are exploratory, so `Icon` leaves the mirroring out of stable builds: a check fails if one joins SYMBOLS. */
export const DIRECTIONAL_ICONS: readonly IconName[] = ['chevron-right', 'bulleted-list', 'curve-mix'];
