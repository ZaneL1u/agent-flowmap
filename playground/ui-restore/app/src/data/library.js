export const user = { name: '林夏' }

/** 每日目标，单位分钟 */
export const goal = {
  done: 18,
  target: 30,
  options: [15, 30, 45, 60],
  remind: true,
  remindAt: '21:30',
}

/** 本周每天读了几分钟；today 是今天的下标 */
export const week = {
  minutes: [22, 33, 17, 45, 18, 0, 0],
  total: 135,
  today: 4,
}

export const books = [
  {
    id: 'shanhai',
    title: '山海之间',
    author: '周野',
    chapter: 12,
    progress: 46,
    tags: ['自然文学', '旅行'],
    score: 9.1,
    words: 264000,
    readers: 12000,
    intro: '作者用三年时间，沿着海岸线和山脊走了两千多公里，记下沿途遇见的人、潮水和风。这是一本适合慢慢读的书。',
    chapters: [
      {
        no: 10,
        title: '渡口',
        minutes: 15,
        status: 'read',
      },
      {
        no: 11,
        title: '盐田',
        minutes: 21,
        status: 'read',
      },
      {
        no: 12,
        title: '灯塔看守人',
        minutes: 24,
        status: 'reading',
      },
      {
        no: 13,
        title: '南风天',
        minutes: 18,
        status: 'todo',
      },
    ],
  },
  {
    id: 'tree',
    title: '一棵树的四季',
    author: '陈望舒',
    chapter: 5,
    progress: 21,
  },
  {
    id: 'night',
    title: '夜航笔记',
    author: '许知远山',
    chapter: 31,
    progress: 88,
  },
]

export const shelfCount = 12
export const findBook = id => books.find(b => b.id === id)
