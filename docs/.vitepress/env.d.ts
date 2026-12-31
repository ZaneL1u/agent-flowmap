declare module '*.vue' {
  import type { DefineComponent } from 'vue'

  const component: DefineComponent
  export default component
}

declare module '*?raw' {
  const text: string
  export default text
}

declare module 'subset-font' {
  import type { Buffer } from 'node:buffer'

  export default function subsetFont(font: Buffer, text: string, options: { targetFormat: 'woff2', variationAxes?: Record<string, number> }): Promise<Buffer>
}
