// 首页问候语: 完全依据电脑当前日期计算, 不依赖写死的年份表.
export type GreetingKind = 'normal' | 'festival' | 'anniversary'

export interface HomeGreeting {
  kind: GreetingKind
  title: string
  subtitle: string | null
}

interface Festival {
  name: string
  wish: '快乐' | '安康'
  description: string
  calendar: 'solar' | 'lunar'
  month: number
  day: number
}

const FESTIVALS: Festival[] = [
  { name: '元旦', wish: '快乐', description: '新的一年从今天开始，写下今年的第一个小目标。', calendar: 'solar', month: 1, day: 1 },
  { name: '劳动节', wish: '快乐', description: '忙了这么久，今天把时间还给自己，好好休息一天。', calendar: 'solar', month: 5, day: 1 },
  { name: '儿童节', wish: '快乐', description: '今天允许自己幼稚一点，去买一支喜欢的冰淇淋。', calendar: 'solar', month: 6, day: 1 },
  { name: '教师节', wish: '快乐', description: '给还记得的老师发一句问候，谢谢当年的耐心。', calendar: 'solar', month: 9, day: 10 },
  { name: '国庆节', wish: '快乐', description: '看看升旗、逛逛老街，和家人一起感受热闹的假期。', calendar: 'solar', month: 10, day: 1 },
  { name: '春节', wish: '快乐', description: '贴春联、吃年夜饭、守岁迎新，愿新的一年顺顺利利。', calendar: 'lunar', month: 1, day: 1 },
  { name: '元宵节', wish: '快乐', description: '赏花灯、猜灯谜、吃元宵，把年味再热闹一次。', calendar: 'lunar', month: 1, day: 15 },
  { name: '端午节', wish: '安康', description: '包粽子、挂艾草、看龙舟，愿家人平安顺遂。', calendar: 'lunar', month: 5, day: 5 },
  { name: '七夕节', wish: '快乐', description: '抬头看看星星，把心意说给在意的人听。', calendar: 'lunar', month: 7, day: 7 },
  { name: '中秋节', wish: '快乐', description: '吃月饼、赏圆月，愿远方的家人也平安团圆。', calendar: 'lunar', month: 8, day: 15 },
  { name: '重阳节', wish: '安康', description: '登高、赏菊、陪长辈聊聊天，把祝福送到他们身边。', calendar: 'lunar', month: 9, day: 9 },
  { name: '腊八节', wish: '快乐', description: '熬一锅腊八粥，年味就从这一碗热气里开始了。', calendar: 'lunar', month: 12, day: 8 },
]

// 除夕不是固定农历日: 春节前一天即除夕, 单独判断.
const NEW_YEARS_EVE: Festival = {
  name: '除夕',
  wish: '快乐',
  description: '贴福字、吃团圆饭、守岁，把旧年的故事好好收个尾。',
  calendar: 'lunar',
  month: 12,
  day: 30,
}

const ANNIVERSARY_YEAR = 2026

let lunarFormatter: Intl.DateTimeFormat | null = null

function getLunarFormatter(): Intl.DateTimeFormat | null {
  if (lunarFormatter) return lunarFormatter
  try {
    lunarFormatter = new Intl.DateTimeFormat('zh-CN-u-ca-chinese', {
      month: 'numeric',
      day: 'numeric',
    })
    return lunarFormatter
  } catch {
    return null
  }
}

interface LunarDate {
  month: number
  day: number
  leap: boolean
}

/** 读取农历月/日, 浏览器不支持农历时返回 null */
function getLunarDate(date: Date): LunarDate | null {
  const formatter = getLunarFormatter()
  if (!formatter) return null

  const match = formatter.format(date).match(/^(闰)?(\d+)-(\d+)$/)
  if (!match) return null

  return {
    month: Number(match[2]),
    day: Number(match[3]),
    leap: Boolean(match[1]),
  }
}

/** 当前日期的农历文案, 用于调试面板核对周年日期 */
export function getLunarDateLabel(date: Date): string | null {
  const lunar = getLunarDate(date)
  if (!lunar) return null
  return `农历${lunar.leap ? '闰' : ''}${lunar.month}月${lunar.day}日`
}

/** 从指定日期起算的下一个 ZTY 周年 */
export function getNextAnniversary(from: Date): { date: Date; years: number } | null {
  const today = new Date(from.getFullYear(), from.getMonth(), from.getDate(), 12)
  const lastYear = Math.max(today.getFullYear(), ANNIVERSARY_YEAR)

  for (let year = lastYear; year <= today.getFullYear() + 2; year++) {
    // 农历二月十六一定落在公历 3 月到 4 月之间
    const cursor = new Date(year, 2, 1, 12)
    const end = new Date(year, 3, 30, 12)
    while (cursor <= end) {
      const lunar = getLunarDate(cursor)
      if (lunar && !lunar.leap && lunar.month === 2 && lunar.day === 16) {
        if (cursor >= today) {
          return { date: new Date(cursor), years: year - ANNIVERSARY_YEAR }
        }
        break
      }
      cursor.setDate(cursor.getDate() + 1)
    }
  }

  return null
}

function findFestival(date: Date): Festival | null {
  const month = date.getMonth() + 1
  const day = date.getDate()

  const solarFestival = FESTIVALS.find(
    (festival) => festival.calendar === 'solar' && festival.month === month && festival.day === day
  )
  if (solarFestival) return solarFestival

  const lunar = getLunarDate(date)
  if (lunar && !lunar.leap) {
    const lunarFestival = FESTIVALS.find(
      (festival) =>
        festival.calendar === 'lunar' && festival.month === lunar.month && festival.day === lunar.day
    )
    if (lunarFestival) return lunarFestival
  }

  // 明天是农历正月初一, 今天就是除夕
  const tomorrow = new Date(date)
  tomorrow.setDate(tomorrow.getDate() + 1)
  const nextLunar = getLunarDate(tomorrow)
  if (nextLunar && !nextLunar.leap && nextLunar.month === 1 && nextLunar.day === 1) {
    return NEW_YEARS_EVE
  }

  return null
}

/**
 * 首页标题规则:
 * 1. 农历二月十六 → ZTY 周年 (从 2026 年开始)
 * 2. 节日 → "节日名"快乐/安康！ + 习俗描述
 * 3. 普通日期 → 有版本: 欢迎回来，开始旅途吧！; 无版本: 该开新坑了
 */
export function getHomeGreeting(date: Date, hasVersion: boolean): HomeGreeting {
  const lunar = getLunarDate(date)
  const years = date.getFullYear() - ANNIVERSARY_YEAR

  if (lunar && !lunar.leap && lunar.month === 2 && lunar.day === 16 && years >= 0) {
    return {
      kind: 'anniversary',
      title: `ZTY 启动器 ${years} 周年！`,
      subtitle:
        years === 0
          ? '2026 年农历二月十六，ZTY 从这里出发。'
          : `农历二月十六，感谢你陪 ZTY 又走过一年。`,
    }
  }

  const festival = findFestival(date)
  if (festival) {
    return {
      kind: 'festival',
      title: `${festival.name}${festival.wish}！`,
      subtitle: festival.description,
    }
  }

  return {
    kind: 'normal',
    title: hasVersion ? '欢迎回来，开始旅途吧！' : '该开新坑了',
    subtitle: null,
  }
}
