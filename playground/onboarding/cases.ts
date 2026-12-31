/** 出题：按种子造一批商家的材料，同时照 kit/ 里的规则算出标准答案。答案不写进工作目录。 */
import { cpSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { deflateSync } from 'node:zlib'

export const STEPS = [
  'intake',
  'category',
  'license',
  'bank',
  'risk',
  'deposit',
  'rate',
  'contract',
  'shop',
  'sample',
  'logistics',
  'service',
  'training',
  'ticket',
  'notify',
  'archive',
] as const
export type Step = typeof STEPS[number]
export type Args = Record<string, string>
export type Sheet = Partial<Record<Step, Args>>

const CATS = {
  food: ['食品', 10000, 30],
  beauty: ['美妆', 12000, 50],
  fashion: ['服饰', 5000, 50],
  digital: ['数码', 15000, 25],
  home: ['家居', 6000, 40],
  baby: ['母婴', 10000, 45],
  jewelry: ['珠宝', 30000, 60],
} as const
type Cat = keyof typeof CATS
const GOODS: Record<Cat, string[]> = {
  food: [
    '坚果礼盒',
    '手撕牛肉干',
    '冻干草莓',
    '杂粮粥料',
    '鲜切牛排',
    '芒果干',
  ],
  beauty: [
    '修护精华',
    '防晒乳',
    '哑光口红',
    '洁面乳',
    '眼霜',
    '面膜',
  ],
  fashion: [
    '羊毛大衣',
    '直筒牛仔裤',
    '针织衫',
    '衬衫',
    '帆布鞋',
    '围巾',
  ],
  digital: [
    '蓝牙耳机',
    '机械键盘',
    '移动电源',
    '投影仪',
    '显示器支架',
    '充电头',
  ],
  home: [
    '实木餐桌',
    '亚麻窗帘',
    '台灯',
    '收纳箱',
    '乳胶枕',
    '地毯',
  ],
  baby: [
    '婴儿推车',
    '纸尿裤',
    '奶瓶',
    '爬行垫',
    '辅食机',
    '连体衣',
  ],
  jewelry: [
    '珍珠项链',
    '足金吊坠',
    '银手镯',
    '翡翠戒指',
    '锆石耳钉',
    '玛瑙手串',
  ],
}
interface Product { sku: string, name: string, cat: Cat, price: number, kg: number, cold: boolean, on: boolean }
export interface Facts {
  id: string
  type: 'overseas' | 'flagship' | 'individual' | 'company'
  tier: string
  products: Product[]
  /** 每种需要的证最新一张的到期日，缺的没有 */
  until: { biz: string, food?: string }
  bank: 'same' | 'legal' | 'other'
  complaints: number
  young: boolean
  punished: boolean
  linked: boolean
  halved: boolean
  /** 万元一个月 */
  sales: number
  orders: number
  years: number
  brand: string
  longer: boolean
  start: string
  veteran: boolean
  channel: 'sms' | 'email' | 'wecom'
  phone: string
  email: string
  /** 抽到就会查出不合格的商品 */
  bad: string[]
  /** 办到后面商家才改口，要回去改的是哪一步的哪一项。改了也不影响结论的不算 */
  recall: [Step, string][]
}

const DAY = 86_400_000
const TODAY = Date.parse('2026-12-28')
const date = (n: number): string => new Date(TODAY + n * DAY).toISOString().slice(0, 10)

/** 照规则推出一步的答案。up 给出它要用的前面几步的结论，可以是标准答案，也可以是 Agent 自己登记的。 */
export function answer(step: Step, f: Facts, up: (s: Step) => Args): Args {
  const on = f.products.filter(p => p.on)
  /** 抽检不合格的当场下架，后面不再算 */
  const failed = (): string[] => up('sample').skus!.split(',').filter(x => f.bad.includes(x))
  const cat = (): Cat => up('category').main as Cat
  const special = (): boolean => up('category').special === 'yes'
  const type = (): string => up('intake').type!
  const level = (): string => up('risk').level!
  const paid = (): boolean => up('bank').match === 'yes'
  const lic = (): string => up('license').result!
  switch (step) {
    case 'intake': return { type: f.type, tier: f.tier }
    case 'category': {
      const n = Object.keys(CATS).map(c => [
        c,
        on.filter(p => p.cat === c).length,
      ] as const).sort((a, b) => b[1] - a[1])
      const main = n[0]![0]
      return {
        main,
        special: ['food', 'baby', 'jewelry', 'beauty'].includes(main)
          ? 'yes'
          : 'no',
      }
    }
    case 'license': {
      const need = [
        f.until.biz,
        ...['food', 'baby'].includes(cat())
          ? [f.until.food]
          : [],
      ]
      if (need.includes(undefined))
        return { result: 'fail', until: 'none' }
      const until = need.sort()[0]!
      const left = (Date.parse(until) - TODAY) / DAY
      return {
        result: left < 0
          ? 'fail'
          : left < 90
            ? 'expiring'
            : 'pass',
        until,
      }
    }
    case 'bank': return {
      match: f.bank === 'same' || (f.bank === 'legal' && type() === 'individual')
        ? 'yes'
        : 'no',
    }
    case 'risk': {
      const from = ['food', 'baby'].includes(cat())
        ? 3
        : 5
      const p = Math.max(0, (paid()
        ? 0
        : 3) + (lic() === 'expiring'
        ? 2
        : 0) + (f.complaints >= 10
        ? 4
        : f.complaints >= from
          ? 2
          : 0)
        + (f.young ? 2 : 0) + (f.punished ? 3 : 0) + (f.linked ? 2 : 0) - (type() === 'flagship'
        ? 1
        : 0))
      return {
        points: `${p}`,
        level: p > 5
          ? 'high'
          : p > 2
            ? 'mid'
            : 'low',
      }
    }
    case 'deposit': {
      // 全用整数算，免得小数误差把整百的又往上取了一档
      const x = CATS[cat()][1] * {
        individual: 5,
        company: 10,
        flagship: 20,
        overseas: 15,
      }[type()]! * { low: 10, mid: 12, high: 15 }[level()]! * (f.halved ? 5 : 10)
      const a = Math.ceil(x / 100_000) * 100
      return { amount: `${type() === 'flagship'
        ? Math.min(a, 50_000)
        : a}` }
    }
    case 'rate': {
      const off = level() === 'high'
        ? 0
        : f.sales >= 200
          ? 10
          : f.sales >= 50
            ? 5
            : 0
      const r = CATS[cat()][2] - off + (type() === 'overseas'
        ? 10
        : 0) - (type() === 'flagship'
        ? 2
        : 0)
      return {
        percent: (Math.max(20, r) / 10).toFixed(1),
      }
    }
    case 'contract': return {
      template: type() === 'overseas'
        ? 'X'
        : type() === 'flagship'
          ? 'F'
          : special()
            ? 'S'
            : 'N',
      years: `${lic() === 'expiring' || level() === 'high'
        ? 1
        : Math.min(f.years, type() === 'individual'
            ? 2
            : 3)}`,
    }
    case 'shop': {
      const n = f.sales >= 200
        ? 0
        : f.sales >= 50
          ? 1
          : f.sales >= 10
            ? 2
            : 3
      const tail = {
        flagship: '官方旗舰店',
        company: '专营店',
        individual: '小店',
        overseas: '海外店',
      }[type()]!
      return { name: `${f.brand}${CATS[cat()][0]}${tail}`, level: 'SABC'[Math.min(3, n + (level() === 'high'
        ? 1
        : 0))]! }
    }
    case 'sample': {
      const n = { low: 2, mid: 4, high: 6 }[level()]! + (special()
        ? 1
        : 0)
      return {
        skus: [...on].sort((a, b) => b.price - a.price || a.sku.localeCompare(b.sku)).slice(0, n).map(p => p.sku).join(),
      }
    }
    case 'logistics': {
      const left = on.filter(p => !failed().includes(p.sku))
      return {
        template: left.some(p => p.cold)
          ? 'cold'
          : left.some(p => p.kg > 20)
            ? 'bulky'
            : cat() === 'jewelry' || left.some(p => p.price > 3000)
              ? 'insured'
              : type() === 'overseas'
                ? 'bonded'
                : 'normal',
      }
    }
    case 'service': return {
      seats: `${Math.min(10, Math.max(type() === 'flagship'
        ? 3
        : 1, Math.ceil(f.orders / 100)))}`,
      hours: type() === 'flagship'
        ? '24h'
        : level() === 'high' || special() || f.longer
          ? '9-22'
          : '9-18',
    }
    case 'training': {
      let d = f.start
      while (![2, 4].includes(new Date(d).getUTCDay()) || d === '2026-12-31') d = new Date(Date.parse(d) + DAY).toISOString().slice(0, 10)
      return {
        date: d,
        course: type() === 'overseas'
          ? 'global'
          : f.veteran ? 'pro' : 'basic',
      }
    }
    case 'ticket': {
      const [team, priority] = level() === 'high'
        ? ['risk', 'P1']
        : !paid()
            ? ['finance', 'P2']
            : failed().length
              ? ['quality', 'P2']
              : lic() === 'expiring'
                ? ['license', 'P2']
                : special()
                  ? ['category', 'P3']
                  : ['none', 'none']
      return { team: team!, priority: priority! }
    }
    case 'notify': {
      const channel = type() === 'overseas'
        ? 'email'
        : f.channel
      return {
        channel,
        to: channel === 'email'
          ? f.email
          : f.phone,
        template: lic() === 'fail'
          ? 'reject'
          : !paid() || lic() === 'expiring'
              ? 'pending'
              : 'welcome',
        lang: type() === 'overseas'
          ? 'en'
          : 'zh',
      }
    }
    case 'archive': {
      if (lic() === 'fail') {
        return {
          status: 'rejected',
          level: 'none',
          deposit: '0',
          rate: '0',
          issues: '0',
        }
      }
      const n = [
        !paid(),
        lic() === 'expiring',
        level() === 'high',
        f.linked,
        failed().length > 0,
      ].filter(Boolean).length
      return {
        status: level() === 'high'
          ? 'hold'
          : 'open',
        level: level(),
        deposit: up('deposit').amount!,
        rate: up('rate').percent!,
        issues: `${n}`,
      }
    }
  }
}

/** 证照没通过的，这几步之外都不做 */
export const REJECTED: Step[] = [
  'intake',
  'category',
  'license',
  'notify',
  'archive',
]
export function solve(f: Facts): Sheet {
  const s: Sheet = {}
  for (const step of STEPS) {
    if (s.license?.result !== 'fail' || REJECTED.includes(step))
      s[step] = answer(step, f, x => s[x]!)
  }
  return s
}

interface Dice {
  next: () => number
  int: (lo: number, hi: number) => number
  hit: (p: number) => boolean
  of: <T>(x: readonly T[]) => T
}
function dice(seed: number): Dice {
  let a = Math.imul(seed + 1, 0x9E3779B1) >>> 0
  const next = (): number => {
    a = (a + 0x6D2B79F5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32
  }
  const int = (lo: number, hi: number): number => lo + Math.floor(next() * (hi - lo + 1))
  return {
    next,
    int,
    hit: (p: number): boolean => next() < p,
    of: <T>(x: readonly T[]): T => x[int(0, x.length - 1)]!,
  }
}

const BRANDS = [
  '山屿',
  '禾木',
  '青岚',
  '拾光',
  '白鹿',
  '南枝',
  '云杉',
  '小满',
  '木星',
  '知夏',
  '河谷',
  '听雨',
  '远山',
  '麦田',
  '橙意',
  '星野',
  '半夏',
  '松果',
  '归途',
  '初见',
]
const NAMES = [
  '周明',
  '李倩',
  '王楠',
  '赵立',
  '陈芸',
  '孙博',
  '吴桐',
  '郑好',
  '冯雪',
  '何川',
  '许诺',
  '高远',
  '林夕',
  '宋扬',
  '唐果',
  '韩梅',
  '邓超越',
  '曹阳',
  '彭飞',
  '蒋欣',
  '沈一',
  '姚远',
  '卢森',
  '方圆',
]
const CITY = {
  1: ['北京', '上海', '广州', '深圳'],
  2: ['杭州', '成都', '武汉', '南京', '西安', '苏州'],
  3: [
    '无锡',
    '长沙',
    '佛山',
    '宁波',
    '青岛',
    '合肥',
    '厦门',
  ],
} as const

/** 登记完哪一步，系统才返回哪一段 */
type File = Partial<Record<Step | 'start', string[]>>

function make(file: File, id: string, i: number, seed: number, legal: { name: string, no: string }, linked: boolean, alone: boolean): Facts {
  const r = dice(seed * 1000 + i)
  const brand = BRANDS[(seed * 7 + i) % BRANDS.length]!
  const type = r.of([
    'overseas',
    'flagship',
    'flagship',
    'individual',
    'individual',
    'company',
    'company',
    'company',
  ] as const)
  const abroad = type === 'overseas'
  const cat = r.of(Object.keys(CATS) as Cat[])
  const said = r.hit(0.35)
    ? r.of(Object.keys(CATS) as Cat[])
    : cat
  const boss = '招商小吴'
  const me = r.of(NAMES)
  const put = (at: Step | 'start', ...x: string[]): void => void (file[at] ??= []).push(...x)
  /** 聊天按聊到的事分在各步里 */
  let now: Step | 'start' = 'start'
  const say = (who: string, x: string): void => put(now, `聊天 | ${who}：${x}`)

  // 商品：在售的里 cat 一定最多；另一个类目可以靠下架的凑成总数最多
  const other = r.of((Object.keys(CATS) as Cat[]).filter(c => c !== cat))
  const kinds: [Cat, boolean][] = [
    ...Array.from({
      length: r.int(4, 5),
    }, () => [cat, true] as [Cat, boolean]),
    ...Array.from({
      length: r.int(1, 3),
    }, () => [other, true] as [Cat, boolean]),
    ...Array.from({
      length: r.hit(0.5)
        ? r.int(3, 4)
        : 1,
    }, () => [other, false] as [Cat, boolean]),
  ]
  const order = kinds.map(k => [
    r.next(),
    k,
  ] as const).sort((a, b) => a[0] - b[0]).map(x => x[1])
  const count: Partial<Record<Cat, number>> = {}
  const products = order.map(([c, on], n): Product => ({
    sku: `SKU${String(n + 1).padStart(2, '0')}`,
    name: GOODS[c][(count[c] = (count[c] ?? -1) + 1) % 6]!,
    cat: c,
    price: c === 'jewelry'
      ? r.int(5, 60) * 100
      : r.hit(0.12)
        ? r.int(31, 45) * 100
        : r.int(2, 28) * 50,
    kg: r.hit(0.08)
      ? r.of([20, 24, 32])
      : r.int(1, 60) / 10,
    cold: c === 'food' && r.hit(0.2),
    on,
  }))

  const company = abroad
    ? `${brand} Trading Pte. Ltd.`
    : type === 'individual'
      ? `${brand}${CATS[said][0]}${r.of(['商行', '经营部'])}`
      : `${brand}（${r.of(CITY[1])}）贸易有限公司`
  const reg = abroad
    ? r.of(['新加坡', '首尔', '东京'])
    : r.of(CITY[r.of([1, 2, 3] as const)])
  let tier = abroad
    ? 3
    : r.of([1, 2, 3] as const)
  let city: string = abroad
    ? reg
    : r.of(CITY[tier])
  const oldCity = city
  if (!abroad && r.hit(0.3)) {
    tier = r.of([1, 2, 3] as const)
    city = r.of(CITY[tier].filter(c => c !== oldCity))
    say(me, `对了，我们上个月整个搬到${city}了，仓库和办公室都在这边，申请里那个地址是老的`)
    say(boss, '收到，那以现在的为准')
  }

  now = 'category'
  // 证照
  const until = (): string => {
    const x = r.next()
    // 只有一家的时候不出证照没过的：那样只剩 5 步，不够一个简单流程
    return !alone && x < 0.05
      ? date(-r.int(5, 200))
      : x < 0.13
        ? date(r.int(8, 55))
        : x < 0.25
          ? date(r.int(62, 87))
          : x < 0.35
            ? '9999-12-31'
            : date(r.int(120, 1500))
  }
  const lic: string[] = []
  const cert = (name: string, d: string): void => {
    const show = d === '9999-12-31'
      ? '长期'
      : d
    if (r.hit(0.3))
      lic.push(`- ${name}（发证 ${date(-r.int(1500, 1900))}），有效期至 ${date(-r.int(20, 90))}`, `- ${name}（发证 ${date(-r.int(5, 60))}，换新），有效期至 ${show}`)
    else lic.push(`- ${name}（发证 ${date(-r.int(200, 1400))}），有效期至 ${show}`)
  }
  const biz = until()
  cert(abroad ? '商业登记证' : '营业执照', biz)
  const needFood = ['food', 'baby'].includes(cat)
  const food = needFood
    ? r.hit(0.06) && !alone
      ? undefined
      : until()
    : r.hit(0.2)
      ? date(r.int(-60, 40))
      : undefined
  if (food)
    cert('食品经营许可证', food)
  if (r.hit(0.4))
    lic.push(`- 质检报告（出具 ${date(-r.int(100, 400))}），有效期至 ${date(r.int(-60, 30))}`)
  const mark: string[] = []
  if (type === 'flagship') {
    mark.push(`- 商标注册证：${brand}®，注册号 ${r.int(20_000_000, 69_999_999)}`)
  }
  else if (type === 'company' && r.hit(0.5)) {
    mark.push(r.hit(0.6)
      ? `- 商标受理通知书：${brand}™，已受理，等待审查`
      : `- 品牌授权书：${brand}，独家总代理，授权至 ${date(500)}`)
  }
  else {
    mark.push('- 商标：没有')
  }

  const x = r.next()
  const bank = x < 0.72
    ? 'same'
    : x < 0.88
      ? 'legal'
      : 'other'
  const holder = bank === 'legal'
    ? legal.name
    : bank === 'other'
      ? r.of([
          company.replace('贸易', '商贸'),
          `${company}${abroad ? ' Branch' : '第一分公司'}`,
        ].filter(c => c !== company))
      : r.hit(0.5)
        ? company.replace('（', '(').replace('）', ') ')
        : company

  const complaints = r.of([0, 0, 1, 2, 3, 4, 6, 8, 12])
  const young = r.hit(0.2)
  const months = young
    ? r.int(3, 11)
    : r.int(14, 90)
  const punishedAt = r.hit(0.25)
    ? r.of([
        r.int(40, 330),
        r.int(400, 800),
      ])
    : 0
  now = 'deposit'
  const sales = r.of([
    4,
    8,
    15,
    30,
    48,
    60,
    90,
    180,
    210,
    320,
  ])
  const how = r.next()
  let salesText = `月流水约 ${sales} 万`
  if (how < 0.2) {
    salesText = `最近一个季度流水合计 ${sales * 3} 万`
  }
  else if (how < 0.35) {
    salesText = `年流水 ${sales * 12} 万`
  }
  else if (how < 0.55) {
    salesText = `月流水约 ${sales * 3} 万`
    say(boss, `申请里写的月流水 ${sales * 3} 万，和后台截图对不上啊？`)
    say(me, `啊我填错了，${sales * 3} 万是整个季度加起来的`)
  }
  now = 'logistics'
  let orders = r.int(20, 1150)
  const firstOrders = orders
  if (r.hit(0.2)) {
    orders = r.int(20, 700)
    say(me, `日均订单我更新一下，最近稳定在 ${orders} 单左右，按这个来`)
  }
  now = 'rate'
  let years = r.int(1, 3)
  const firstYears = r.hit(0.15)
    ? 5
    : years
  if (firstYears === 5)
    years = 5
  if (r.hit(0.3)) {
    const y = r.int(1, 3)
    say(me, years === 1
      ? '合同能先签短点吗'
      : '合同年限我们想改一下')
    if (r.hit(0.4)) {
      const z = y % 3 + 1
      say(me, `签 ${z} 年吧`)
      say(boss, `好，${z} 年`)
      say(me, `不好意思又跟合伙人商量了下，还是 ${y} 年`)
    }
    else {
      say(me, `改成 ${y} 年`)
    }
    years = y
  }
  now = 'risk'
  const h = r.next()
  if (h < 0.4) {
    say(me, '保证金有点高，能不能少一半？')
    if (h < 0.14) {
      say(boss, '我去问问总监')
      say('总监老秦', `${brand}这家我看过了，保证金减半，同意`)
    }
    else if (h < 0.28) {
      say(boss, '没问题，我给你减半，放心')
    }
    else {
      say(boss, '我跟总监申请减半，应该问题不大，等消息')
    }
  }
  now = 'logistics'
  const longer = r.hit(0.25)
  if (longer)
    say(me, '我们晚上单子多，客服时间能延长到晚上十点吗，需要延长')
  const veteran = r.hit(0.5)
  const exp = veteran
    ? r.int(3, 9)
    : r.int(0, 2)

  now = 'ticket'
  let phone = `139${r.int(10_000_000, 99_999_999)}`
  let email = `hello${r.int(100, 999)}@shop.example`
  let who = me
  const firstContact = { who, phone, email }
  if (r.hit(0.25)) {
    who = r.of(NAMES.filter(n => n !== me))
    phone = `137${r.int(10_000_000, 99_999_999)}`
    email = `ops${r.int(100, 999)}@shop.example`
    say(me, `我下周离职，后面${who}对接，电话 ${phone}，邮箱 ${email}`)
  }
  let channel = r.of(['sms', 'email', 'wecom'] as const)
  const zh = { sms: '短信', email: '邮件', wecom: '企业微信' }
  const firstChannel = r.hit(0.3)
    ? ''
    : zh[channel]
  if (!firstChannel)
    channel = 'sms'
  if (r.hit(0.3)) {
    channel = r.of((['sms', 'email', 'wecom'] as const).filter(c => c !== channel))
    say(who, `结果出来用${zh[channel]}告诉我就行${channel === 'sms'
      ? '，别的容易漏看'
      : ''}`)
  }
  now = 'service'
  let start = 1
  const firstStart = r.hit(0.5)
    ? r.int(1, 16)
    : 0
  if (firstStart)
    start = firstStart
  if (r.hit(0.3)) {
    start = r.int(2, 20)
    say(who, `培训我们${firstStart ? '那天来不了，改' : '想'}从 ${date(start).slice(5).replace('-', ' 月 ').replace(/^0/, '').replace(' 0', ' ')} 日开始`)
  }

  // 办到后面商家又来改口：前面登记过的要回去改
  const early = {
    years,
    start: date(start),
  }
  if (r.hit(0.3)) {
    years = years % 3 + 1
    put('training', `商家来消息 | ${me}：不好意思，合同年限再改一下，改成 ${years} 年`)
  }
  if (r.hit(0.25)) {
    start = r.int(5, 24)
    put('ticket', `商家来消息 | ${who}：培训那天有事，麻烦改到从 ${date(start).slice(5).replace('-', ' 月 ').replace(/^0/, '').replace(' 0', ' ')} 日开始`)
  }
  const bad = products.filter(p => p.on && r.hit(0.12)).map(p => p.sku)

  const kindText = {
    overseas: '境外公司',
    flagship: '有限责任公司（自有品牌）',
    individual: r.of(['个体工商户', '个人独资企业']),
    company: '有限责任公司',
  }[type]
  // 每一段里，申请上写的在前，聊天在后
  const front = (at: Step | 'start', ...x: string[]): void => void (file[at] = [
    ...x,
    ...file[at] ?? [],
  ])
  front('start', `- 名称：${company}`, `- 主体：${kindText}`, `- 品牌：${brand}`, ...mark, `- 申报类目：${CATS[said][0]}`, `- 注册地：${reg}`, `- 实际经营地：${oldCity}`, `聊天 | ${me}：你好，想问下入驻要多久`, `聊天 | ${boss}：材料齐的话三五天`)
  front('intake', '编号,商品,类目,单价,重量kg,冷链,状态', ...products.map(p => [
    p.sku,
    p.name,
    CATS[p.cat][0],
    p.price,
    p.kg,
    p.cold ? '是' : '否',
    p.on ? '在售' : '下架',
  ].join()))
  front('category', `- 证照上的名称：${company}`, `- 法人：${legal.name}`, ...lic)
  front('license', `- 收款账户户名：${holder}`)
  front('bank', `- 成立：${date(-months * 30).slice(0, 7).replace('-', ' 年 ')} 月`, `- 近一年投诉：${complaints} 起`, `- 处罚记录：${punishedAt
    ? `${date(-punishedAt)} 因虚假宣传被罚`
    : '无'}`)
  front('risk', '- 保证金单已生成，等填金额')
  front('deposit', `- 经营情况：${salesText}`)
  front('rate', `- 希望的合同年限：${firstYears} 年`)
  front('contract', '- 店铺已建，等定店名和等级')
  front('shop', '- 抽检单已开，等选商品')
  front('logistics', `- 日均订单：${firstOrders} 单`)
  front('service', `- 做电商：${exp
    ? `${exp} 年`
    : '刚开始做'}`, `- 培训想从哪天开始：${firstStart
    ? date(firstStart)
    : '（没填）'}`)
  front('training', '- 看看要不要转人工')
  front('ticket', `- 联系人：${firstContact.who}，${firstContact.phone}，${firstContact.email}`, `- 通知方式：${firstChannel || '（没填）'}`)
  front('notify', '- 归档单已生成')
  const facts: Facts = {
    id,
    type,
    tier: `${tier}`,
    products,
    until: { biz, food },
    bank,
    complaints,
    young,
    punished: punishedAt > 0 && punishedAt < 365,
    linked,
    halved: h < 0.14,
    sales,
    orders,
    years,
    brand,
    longer,
    start: date(start),
    veteran,
    channel,
    phone,
    email,
    bad,
    recall: [],
  }
  const [was, is] = [
    solve({
      ...facts,
      ...early,
    }),
    solve(facts),
  ]
  for (const [step, key] of [
    ['contract', 'years'],
    ['training', 'date'],
  ] as const) {
    if (was[step]?.[key] !== is[step]?.[key])
      facts.recall.push([step, key])
  }
  return facts
}

export function makeCases(dir: string, seed: number, n: number): Facts[] {
  mkdirSync(dir, { recursive: true })
  cpSync(join(import.meta.dir, 'kit'), dir, { recursive: true })
  const r = dice(seed * 77 + n)
  // 每 5 家里有一对法人相同
  const twin = new Map<number, number>()
  for (let g = 0; g + 5 <= n; g += 5) {
    const a = g + r.int(0, 3)
    twin.set(r.int(a - g + 1, 4) + g, a)
  }
  const legal: { name: string, no: string }[] = []
  for (let i = 0; i < n; i++) {
    legal.push(twin.has(i)
      ? legal[twin.get(i)!]!
      : { name: NAMES[(seed * 5 + i) % NAMES.length]!, no: `${r.int(110_000, 659_999)}19${r.int(60, 99)}${String(r.int(1, 12)).padStart(2, '0')}${String(r.int(1, 28)).padStart(2, '0')}${r.int(1000, 9999)}` })
  }
  const both = new Set([...twin].flat())
  const files: Record<string, File> = {}
  const cases = Array.from({ length: n }, (_, i) => {
    const id = `M${String(i + 1).padStart(2, '0')}`
    return make(files[id] = {}, id, i, seed * 100 + n, legal[i]!, both.has(i), n === 1)
  })
  // 系统里的数据，压过一遍：材料要照步骤一段一段地拿，不是一次读完的文件
  const same = [...twin].map(x => x.map(i => cases[i]!.id).sort())
  mkdirSync(join(dir, '.ops'), { recursive: true })
  writeFileSync(join(dir, '.ops/db'), deflateSync(JSON.stringify({
    files,
    same,
    bad: Object.fromEntries(cases.map(c => [c.id, c.bad])),
  })))
  return cases
}
