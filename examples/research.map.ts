/**
 * 不写代码的流程：把一个问题查清楚，写成一页结论，人看过以后发到 webhook。
 * 生成 JSON：bun packages/kit/src/cli.ts build examples/research.map.ts
 */
import { chain, defineMap } from '../packages/kit/src/index.ts'

export default defineMap({
  id: 'research',
  name: '查清一个问题',
  description: '拆问题 → 逐个查证 → 写结论 → 验收 → 发出去',
  goal: '提问的人拿到结论就能做决定，不用自己再查一遍',
  inputs: {
    type: 'object',
    required: ['question', 'webhook'],
    properties: {
      question: { type: 'string', minLength: 6, description: '要查清的问题' },
      webhook: { type: 'string', description: '结论发到哪里（接收 JSON 的地址）' },
    },
  },
  outputs: ['brief'],
  nodes: [
    {
      id: 'split',
      type: 'agent',
      name: '拆成小问题',
      readOnly: true,
      prompt: '要查清的问题：{{inputs.question}}\n\n拆成 2～5 个能分别查证的小问题。',
      outputs: [
        {
          name: 'questions',
          path: 'work/questions.json',
          schema: {
            type: 'array',
            minItems: 2,
            maxItems: 5,
            items: {
              type: 'object',
              required: ['key', 'ask'],
              properties: {
                key: { type: 'string', pattern: '^[a-z0-9-]+$' },
                ask: { type: 'string' },
              },
            },
          },
        },
      ],
      accept: [
        { id: 'cover', text: '小问题都有答案时，原问题就有答案；写得出每个小问题管原问题的哪一部分' },
      ],
    },
    {
      id: 'dig',
      type: 'agent',
      name: '查证',
      forEach: { items: 'questions#', parallel: 3 },
      // 几项同时在查：每一项只能写自己的产物，不能碰别人的
      writes: [],
      // 小问题本身问错了，可以退回去重拆
      rejectTo: ['split'],
      prompt: '查证这个小问题：{{item.ask}}\n\n先找一手来源（官方文档、公告、原始数据）。查不到就写查不到。',
      outputs: [
        { name: 'facts', path: 'work/facts/{{item.key}}.md' },
      ],
      accept: [
        { id: 'source', text: '每个说法后面都有链接，链接里能找到这句话', run: 'grep -q "https\\?://" "work/facts/$FLOWMAP_ITEM_KEY.md"' },
        { id: 'both', text: '找过反面证据，写明了找到什么或者没找到' },
      ],
    },
    {
      id: 'write',
      type: 'stage',
      name: '写结论',
      goal: '没参与调研的人两分钟内读懂结论，并且知道哪些还不确定',
      accept: [
        { id: 'short', text: '不超过 60 行', run: 'test "$(wc -l < brief.md)" -le 60' },
        { id: 'answer', text: '第一段就回答了原问题' },
        { id: 'true', text: '每个结论都能在查证记录里找到依据，没有超出依据的推断' },
        { id: 'go', text: '可以发出去', by: 'human' },
      ],
      nodes: [
        {
          id: 'brief',
          type: 'agent',
          name: '写一页结论',
          writes: ['brief.md'],
          prompt: '原问题：{{inputs.question}}\n\n根据查证记录写一页结论。',
          outputs: [
            { name: 'brief', path: 'brief.md' },
          ],
          // 查证记录前后矛盾、撑不起结论时，带着证据退回去重查
          rejectTo: ['dig'],
          accept: [
            { id: 'unsure', text: '不确定的地方单独列出来，写明还差什么证据' },
          ],
        },
      ],
    },
    {
      id: 'send',
      type: 'http',
      name: '发出去',
      once: true,
      request: {
        url: '{{inputs.webhook}}',
        body: { question: '{{inputs.question}}', brief: '{{artifacts.brief}}' },
      },
    },
  ],
  edges: chain('split', 'dig', 'write', 'send'),
})
