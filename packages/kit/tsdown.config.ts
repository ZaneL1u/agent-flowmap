import { defineConfig } from 'tsdown'

export default defineConfig({
  entry: ['src/index.ts', 'src/step.ts', 'src/cli.ts'],
  // package.json 里已有 "type": "module"，用 .js 就够了
  fixedExtension: false,
  dts: {
    entry: ['src/index.ts', 'src/step.ts'],
  },
  exports: {
    exclude: ['cli'],
    bin: { 'flowmap-kit': './src/cli.ts' },
  },
  publint: true,
  attw: { level: 'error' },
})
