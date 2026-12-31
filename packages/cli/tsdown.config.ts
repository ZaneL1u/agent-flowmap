import { defineConfig } from 'tsdown'

export default defineConfig({
  entry: 'src/flowmap.ts',
  fixedExtension: false,
  target: 'node18',
  dts: false,
})
