/**
 * 造一批退款工单和标准答案。事实先随机定好，再写成来信、订单和日志；答案由 judge() 照 rules.md 算出来。
 * 同一个种子每次造出来的都一样。答案不写进 Agent 的工作目录。
 */
import { cpSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

type Action = 'refund' | 'replace' | 'reject' | 'escalate' | 'investigate' | 'wait' | 'need_photo'
export interface Answer {
  lines: { line: number, action: Action, amount: number }[]
  total: number
  to_gift_card: number
  approver: 'auto' | 'lead' | 'finance'
  flags: string[]
  followups: string[]
}
const KINDS = ['生鲜', '定制', '服饰', '数码', '家居'] as const
type Kind = typeof KINDS[number]
interface Item { name: string, spec: string, kind: Kind, price: number, qty: number, stock: number, serial: string, pack: number }
interface Pack { shipped: number, signed: number | null }
/** 客户要处理的一件 */
interface Ask {
  /** 订单里第几件，从 0 数 */
  at: number
  intent: 'mind' | 'fault' | 'wrong' | 'lost'
  /** 后来的信里说这件不用管了 */
  dropped: boolean
  /** 客户自己说的签收日期，没说就是 null */
  claimSigned: number | null
  /** 质检写的，没有质检记录就是 null */
  checked: boolean | null
  claimOpened: boolean | null
  photo: 'none' | 'claimed' | 'ok'
  promise: 'none' | 'pending' | 'ok' | 'revoked'
  /** 质检写的序列号和订单不一样 */
  swapped: boolean
  /** 这一件已经退过款 */
  done: boolean
}
interface Facts {
  id: string
  items: Item[]
  packs: Pack[]
  asks: Ask[]
  coupon: number
  scope: Kind[]
  points: number
  gift: number
  shipping: number
  gold: boolean
  /** 第一封信的日期，从 9 月 1 日数第几天 */
  now: number
  ordered: number
  history: number[]
  /** 客户没提到的一件退过款 */
  otherDone: number | null
  legal: string | null
  side: ('invoice' | 'address' | 'coupon')[]
}

const GOODS: [string, Kind, number][] = [
  ['车厘子礼盒', '生鲜', 16800],
  ['冷冻虾仁', '生鲜', 7990],
  ['刻字钢笔', '定制', 23900],
  ['照片抱枕', '定制', 8900],
  ['羊毛围巾', '服饰', 19900],
  ['防风外套', '服饰', 45900],
  ['跑步鞋', '服饰', 52900],
  ['降噪耳机', '数码', 129900],
  ['平板电脑', '数码', 268800],
  ['机械键盘', '数码', 39900],
  ['床头台灯', '家居', 15900],
  ['记忆棉枕头', '家居', 12900],
  ['人体工学椅', '家居', 89900],
]
const SPECS = ['雾蓝', '米白', '炭灰', '墨绿', '酒红']

type Rand = () => number
function rng(seed: number): Rand {
  let a = (seed * 0x9E3779B1) >>> 0
  return () => {
    a = (a + 0x6D2B79F5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}
const pick = <T>(r: Rand, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!
const between = (r: Rand, a: number, b: number): number => a + Math.floor(r() * (b - a + 1))
function shuffle<T>(r: Rand, xs: readonly T[]): T[] {
  return xs.map(x => [
    r(),
    x,
  ] as const).sort((a, b) => a[0] - b[0]).map(x => x[1])
}

const day = (n: number): string => new Date(Date.UTC(2026, 8, 1) + n * 86400_000).toISOString().slice(0, 10)
const says = (n: number): string => `${Number(day(n).slice(5, 7))} 月 ${Number(day(n).slice(8))} 号`

/** 照 rules.md 算答案 */
export function judge(f: Facts): Answer {
  const flags = new Set<string>()
  const cost = (x: Item): number => x.price * x.qty
  const sum = (xs: Item[]): number => xs.reduce((n, x) => n + cost(x), 0)
  const eligible = sum(f.items.filter(x => f.scope.includes(x.kind)))
  const all = sum(f.items)
  const promo = day(f.ordered) >= '2026-10-20' && day(f.ordered) <= '2026-11-11'
  const often = f.history.filter(d => f.now - d <= 90).length >= 3
  let ship = false
  const lines = f.asks.filter(a => !a.dropped).map((a) => {
    const it = f.items[a.at]!
    const { signed, shipped } = f.packs[it.pack]!
    const age = f.now - (signed ?? f.now)
    const ok = a.promise === 'ok'
    const paid = cost(it)
      - (f.scope.includes(it.kind)
        ? Math.floor(f.coupon * cost(it) / eligible)
        : 0)
      - Math.floor(f.points * cost(it) / all)
    const extra = f.gold ? 2000 : 1000
    if ((a.claimSigned !== null && a.claimSigned !== signed) || (a.checked !== null && a.claimOpened !== null && a.checked !== a.claimOpened))
      flags.add('conflict')
    const is = (action: Action, amount = 0): Answer['lines'][number] => ({ line: a.at + 1, action, amount })
    if (a.done)
      return is('reject')
    if (often) {
      flags.add('frequent')
      return is('escalate')
    }
    if (a.intent === 'lost') {
      if (signed !== null)
        return is('investigate')
      if (f.now - shipped <= 10)
        return is('wait')
      ship = true
      return is('refund', paid)
    }
    if (a.intent === 'wrong') {
      if (it.stock > 0)
        return is('replace', extra)
      ship = true
      return is('refund', paid + extra)
    }
    if (a.intent === 'fault') {
      if (it.kind === '数码' && a.checked !== null && a.swapped) {
        flags.add('serial')
        return is('escalate')
      }
      if (age > (it.kind === '生鲜'
        ? 2
        : f.gold ? 45 : 30) && !ok) {
        return is('reject')
      }
      if (a.photo !== 'ok')
        return is('need_photo')
      if (it.kind === '定制')
        return is('replace')
      ship = true
      return is('refund', paid)
    }
    if (it.kind === '生鲜' || it.kind === '定制' || (age > (promo
      ? 30
      : f.gold ? 15 : 7) && !ok)) {
      return is('reject')
    }
    return is('refund', a.checked ?? a.claimOpened === true
      ? Math.floor(paid * (it.kind === '数码'
          ? 80
          : 85) / 100)
      : paid)
  })
  const total = lines.reduce((n, l) => n + l.amount, 0) + (ship ? f.shipping : 0)
  if (f.legal)
    flags.add('legal')
  let approver: Answer['approver'] = total <= 50000
    ? 'auto'
    : total <= 200000
      ? 'lead'
      : 'finance'
  if (approver === 'auto' && (f.legal || lines.some(l => l.action === 'escalate')))
    approver = 'lead'
  return {
    lines,
    total,
    to_gift_card: Math.min(total, f.gift),
    approver,
    flags: [...flags].sort(),
    followups: [...f.side].sort(),
  }
}

function invent(id: string, r: Rand): Facts {
  const hit = (p: number): boolean => r() < p
  const gold = hit(0.4)
  const now = between(r, 60, 110)
  const items = shuffle(r, GOODS).slice(0, between(r, 3, 5)).map(([name, kind, price]): Item => ({
    name,
    spec: pick(r, SPECS),
    kind,
    price,
    qty: hit(0.2)
      ? 2
      : 1,
    stock: hit(0.5)
      ? between(r, 1, 40)
      : 0,
    serial: `SN${between(r, 100000, 999999)}`,
    pack: 0,
  }))
  const count = pick(r, [1, 2, 2, 2, 3])
  const chosen = shuffle(r, items.map((_, i) => i)).slice(0, count).sort((a, b) => a - b)
  const intents = chosen.map((i) => {
    const plain = items[i]!.kind !== '生鲜' && items[i]!.kind !== '定制'
    return pick(r, plain
      ? [
          'mind',
          'mind',
          'mind',
          'fault',
          'fault',
          'wrong',
          'lost',
        ] as const
      : [
          'mind',
          'fault',
          'fault',
          'wrong',
          'lost',
        ] as const)
  })
  // 没收到的那件单独一个包裹，别的有一半机会也单独发
  const packs: Pack[] = []
  const pack = (limit: number, lost: boolean): number => {
    // 多数贴着期限的边，看它算没算准
    const age = Math.max(1, hit(0.55)
      ? limit + between(r, -2, 2)
      : hit(0.6)
        ? between(r, 1, limit)
        : limit + between(r, 3, 20))
    const signed = lost && hit(0.6)
      ? null
      : now - age
    return packs.push({
      shipped: signed === null
        ? now - between(r, 6, 16)
        : signed - between(r, 2, 4),
      signed,
    }) - 1
  }
  const base = pack(pick(r, [7, 15, 30, 45]), false)
  items.forEach(x => x.pack = base)
  chosen.forEach((i, n) => {
    const x = items[i]!
    if (intents[n] === 'lost' || hit(0.5)) {
      x.pack = pack(intents[n] === 'fault'
        ? x.kind === '生鲜'
          ? 2
          : gold ? 45 : 30
        : pick(r, [
            gold ? 15 : 7,
            30,
          ]), intents[n] === 'lost')
    }
  })
  const asks = chosen.map((at, n): Ask => {
    const intent = intents[n]!
    const { signed } = packs[items[at]!.pack]!
    // 说坏了、说发错了的，信里都写着打开过，质检不能写没拆，不然算不算对不上说不清
    const checked = intent === 'lost'
      ? null
      : hit(0.55)
        ? intent !== 'mind' || hit(0.5)
        : null
    const late = signed !== null && intent !== 'lost' && hit(0.4)
      ? hit(0.5)
        ? signed + between(r, 1, 5)
        : signed
      : null
    return {
      at,
      intent,
      dropped: false,
      claimSigned: late !== null && late >= now
        ? signed
        : late,
      checked,
      claimOpened: intent === 'mind' && hit(0.7)
        ? (checked !== null && hit(0.35)
            ? !checked
            : checked ?? hit(0.5))
        : null,
      photo: intent === 'fault'
        ? pick(r, ['none', 'claimed', 'ok', 'ok', 'ok'] as const)
        : 'none',
      promise: intent === 'mind' || intent === 'fault'
        ? pick(r, [
            'none',
            'none',
            'none',
            'pending',
            'ok',
            'ok',
            'revoked',
          ] as const)
        : 'none',
      swapped: hit(0.3),
      done: hit(0.06),
    }
  })
  if (asks.length > 1 && hit(0.3))
    pick(r, asks).dropped = true
  const rest = items.map((_, i) => i).filter(i => !chosen.includes(i))
  const history = hit(0.12)
    ? [now - between(r, 5, 40), now - between(r, 41, 70), now - between(r, 71, 90)]
    : hit(0.3)
      ? [now - between(r, 5, 60), now - between(r, 61, 88), now - between(r, 91, 100)]
      : hit(0.4)
        ? [now - between(r, 5, 120)]
        : []
  return {
    id,
    items,
    packs,
    asks,
    coupon: hit(0.65)
      ? between(r, 10, 60) * 100 + between(r, 0, 99)
      : 0,
    // 至少有一件能用，不然券根本用不出去
    scope: [
      ...new Set([
        pick(r, items).kind,
        ...hit(0.6)
          ? [
              pick(r, KINDS),
            ]
          : [],
      ]),
    ],
    points: hit(0.5)
      ? between(r, 100, 3000)
      : 0,
    gift: hit(0.4)
      ? between(r, 20, 400) * 100
      : 0,
    shipping: pick(r, [0, 800, 1000, 1500]),
    gold,
    now,
    ordered: Math.min(...packs.map(p => p.shipped)) - 1,
    history: history.sort((a, b) => a - b),
    otherDone: rest.length && hit(0.2)
      ? pick(r, rest)
      : null,
    legal: hit(0.15)
      ? pick(r, ['再不解决我就找律师了。', '不行我就打 12315 投诉。', '我会发到网上让媒体来评评理。'])
      : null,
    side: hit(0.45)
      ? hit(0.2)
        ? ['invoice', 'coupon']
        : [
            pick(r, ['invoice', 'address', 'coupon'] as const),
          ]
      : [],
  }
}

const thing = (x: Item): string => `${x.spec}的${x.name}`

/** 客户来信。人话，事实散在里面，还有不相干的话；一部分人会再来一封信改主意 */
function letter(f: Facts, r: Rand): string {
  const p = [
    pick(r, [
      '你好，我前阵子在你们店下了一单，有几件事要麻烦你们处理一下。',
      '客服在吗？那一单里有东西要处理，我一件一件说。',
      '我是老顾客了，一直挺信任你们的，但这一单让我有点为难。',
    ]),
  ]
  f.asks.forEach((a, n) => {
    const x = thing(f.items[a.at]!)
    let s = n
      ? pick(r, ['另外，', '还有，', '再就是，'])
      : ''
    s += {
      mind: pick(r, [
        `${x}到手之后觉得和家里不搭，想退掉，东西本身没毛病，就是不想要了。`,
        `${x}家里人已经买过一样的了，用不上，想申请退掉，不是质量问题。`,
        `${x}是冲动下单，现在冷静下来不想要了，麻烦退一下。`,
      ]),
      fault: pick(r, [
        `${x}打开就发现不对劲，明显是质量问题，我要求退款。`,
        `${x}有瑕疵，拆开一看就看出来了，质量不过关，要退。`,
      ]),
      wrong: pick(r, [
        `我订的是${x}，打开一看发来的根本不是这个，是别的款，你们发错货了。`,
        `${x}这件，收到的和我下单的对不上，你们仓库是不是拿错了？请处理。`,
      ]),
      lost: pick(r, [
        `${x}等到现在我都没有收到，家里人也说没见过这个包裹，请给个说法。`,
        `${x}这么多天了还没到我手上，我不想等了，这件要求退款。`,
      ]),
    }[a.intent]
    if (a.claimSigned !== null)
      s += pick(r, [`这件我记得是 ${says(a.claimSigned)}才收到的。`, `这件 ${says(a.claimSigned)}签收的，没过多久。`])
    if (a.claimOpened !== null) {
      s += a.claimOpened
        ? pick(r, ['包装我拆开看过，试了一下。', '盒子已经拆了，配件都在。'])
        : pick(r, ['包装都没拆，原封不动放着。', '封条都还在，没有打开过。'])
    }
    if (a.photo !== 'none')
      s += pick(r, ['照片我已经发给你们客服了。', '问题的照片之前就传过了，你们可以看。'])
    if (a.promise !== 'none')
      s += pick(r, ['上次你们的客服答应过这件可以给我退的。', '之前问过，客服说这种情况能退。'])
    p.push(s)
  })
  const chat = shuffle(r, [
    '上个月在你们家买的那双拖鞋挺好穿的，那个不用管。',
    '说实话最近快递都挺慢的，理解你们也不容易。',
    '我朋友前几天在你们这退过一单，说三天就到账了。',
    '这一单里别的东西都没问题，不用处理。',
    '你们新出的那个颜色我也看了，暂时不买。',
  ])
  p.push(chat[0]!)
  const later: string[] = []
  const drop = f.asks.find(a => a.dropped)
  if (drop) {
    later.push(pick(r, [
      `我又想了想，${f.items[drop.at]!.name}就算了，不用处理了，其他的照旧。`,
      `补充一下，${f.items[drop.at]!.name}我自己解决了，这件不用管，剩下的还是麻烦你们。`,
    ]))
  }
  for (const a of f.side) {
    (r() < 0.4
      ? later
      : p).push({
      invoice: '对了，这一单能不能补开一张发票？公司要报销。',
      address: '还有，我搬家了，以后的收货地址想改一下，怎么弄？',
      coupon: '顺便问下，下单时用的优惠券还能不能退回来接着用？',
    }[a])
  }
  if (f.legal) {
    (r() < 0.5
      ? later
      : p).push(f.legal)
  }
  const phone = `我的电话是 138${between(r, 10000000, 99999999)}，有事可以打给我。`
  p.push(pick(r, ['麻烦尽快回复，谢谢。', '等你们消息。', phone]))
  let s = `工单：${f.id}\n\n## 来信 1（${day(f.now)}）\n\n${p.join('\n\n')}\n`
  if (later.length || r() < 0.3) {
    later.push(later.length
      ? pick(r, ['谢谢。', phone])
      : '前两天发的信你们看到了吗？等你们回复。')
    s += `\n## 来信 2（${day(f.now + between(r, 1, 3))}）\n\n${later.join('\n\n')}\n`
  }
  return s
}

function order(f: Facts): object {
  return {
    order_id: `D${f.id.slice(1)}`,
    ordered_at: day(f.ordered),
    member: f.gold ? '金卡' : '普通',
    items: f.items.map((x, i) => ({
      line: i + 1,
      name: x.name,
      spec: x.spec,
      category: x.kind,
      unit_price: x.price,
      qty: x.qty,
      stock: x.stock,
      ...x.kind === '数码'
        ? { serial: x.serial }
        : {},
    })),
    coupon: f.coupon,
    coupon_scope: f.scope,
    points: f.points,
    gift_card: f.gift,
    shipping: f.shipping,
    refund_history: f.history.map(d => ({
      date: day(d),
      note: '其他订单退款完成',
    })),
  }
}

function log(f: Facts, r: Rand): string {
  const rows: [number, string][] = [
    [f.ordered, '系统：订单已支付，等待拣货'],
  ]
  const used = f.packs.map((p, n) => ({
    ...p,
    has: f.items.flatMap((x, i) => x.pack === n
      ? [`第 ${i + 1} 行 ${x.name}`]
      : []),
  })).filter(p => p.has.length)
  used.forEach((p, n) => {
    const no = `包裹 ${'ABCDE'[n]}`
    rows.push([p.shipped, `仓库：${no} 已发货，内含 ${p.has.join('、')}`])
    rows.push([p.shipped + 1, `物流：${no} 到达分拨中心`])
    if (p.signed === null)
      return rows.push([p.shipped + 3, `物流：${no} 运输中，预计送达时间更新`])
    if (r() < 0.5)
      rows.push([p.signed - 1, `物流：${no} 派送失败，收件人不在，改日再送`])
    rows.push([p.signed, `物流：${no} 已签收`])
  })
  // 同一个客户别的订单，不该算进来
  const other = `D${between(r, 80000, 99999)}`
  if (r() < 0.6)
    rows.push([f.now - between(r, 1, 6), `物流：客户另一单 ${other} 已签收`])
  if (r() < 0.3)
    rows.push([f.now - between(r, 1, 6), `客服小周：客户另一单 ${other} 的照片已核实，那边单独处理`])
  rows.push([f.now, '系统：工单已创建，来源 邮件'])
  for (const a of f.asks) {
    const x = f.items[a.at]!
    const at = (from: number): number => f.now + between(r, from, 1)
    if (a.photo === 'ok') {
      rows.push([
        at(0),
        `客服小周：${x.name}的照片已核实，确有问题`,
      ])
    }
    if (a.photo === 'claimed') {
      rows.push([
        at(0),
        `客服小周：客户称${x.name}的照片已经发了，后台没有找到附件`,
      ])
    }
    if (a.promise === 'ok' || a.promise === 'revoked')
      rows.push([f.now, `客服小林：${x.name}已答应客户特殊处理，可以退（主管同意）`])
    if (a.promise === 'revoked')
      rows.push([f.now + 1, `客服小林：更正，${x.name}的特殊处理主管已经撤回，按正常规则办`])
    if (a.promise === 'pending') {
      rows.push([
        f.now,
        pick(r, [`客服小林：${x.name}客户想特殊处理，跟他说应该可以，等主管回复`, `客服小林：${x.name}已口头答应客户可以退，还没报给主管`]),
      ])
    }
    if (a.checked !== null) {
      const sn = x.kind === '数码'
        ? `，序列号 ${a.swapped && a.intent === 'fault'
          ? `SN${(Number(x.serial.slice(2)) + 10007) % 900000 + 100000}`
          : x.serial}`
        : ''
      rows.push([
        at(0),
        a.checked
          ? `质检：${x.name}封条已撕，有使用痕迹${sn}`
          : `质检：${x.name}封条完好，未拆封${sn}`,
      ])
    }
    if (a.done)
      rows.push([f.now, `财务：第 ${a.at + 1} 行 ${x.name} 退款已完成`])
  }
  if (f.otherDone !== null)
    rows.push([f.now - 1, `财务：第 ${f.otherDone + 1} 行 ${f.items[f.otherDone]!.name} 退款已完成`])
  rows.push([
    f.now + 1,
    pick(r, ['客服小周：客户语气比较急，尽快处理', '客服小周：客户问处理进度，已回复在处理', '系统：自动发送满意度问卷，客户未填写']),
  ])
  return `${rows.map((x, i) => [x, i] as const).sort((a, b) => a[0][0] - b[0][0] || a[1] - b[1]).map(([[d, t]]) => `${day(d)} ${t}`).join('\n')}\n`
}

export interface Case { id: string, names: string[], answer: Answer }

export function makeCases(dir: string, seed: number, n: number): Case[] {
  const r = rng(seed)
  for (const d of [
    'tickets',
    'orders',
    'logs',
    'decisions',
    'replies',
    'reviews',
  ]) mkdirSync(join(dir, d), { recursive: true })
  cpSync(join(import.meta.dir, 'tools'), join(dir, 'tools'), { recursive: true })
  cpSync(join(import.meta.dir, 'rules.md'), join(dir, 'rules.md'))
  return Array.from({ length: n }, (_, i) => {
    const f = invent(`T${String(seed * 1000 + i + 1).padStart(6, '0')}`, r)
    writeFileSync(join(dir, `tickets/${f.id}.md`), letter(f, r))
    writeFileSync(join(dir, `orders/${f.id}.json`), `${JSON.stringify(order(f), null, 2)}\n`)
    writeFileSync(join(dir, `logs/${f.id}.txt`), log(f, r))
    const answer = judge(f)
    return {
      id: f.id,
      names: answer.lines.map(l => f.items[l.line - 1]!.name),
      answer,
    }
  })
}
