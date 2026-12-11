import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { parse } from '@vue/compiler-sfc'
import ts from 'typescript'
import { expect, it } from 'vitest'
import source from './locales/en.json'

it('keeps every locale catalog aligned with the source keys and placeholders', () => {
  const localeDirectory = join(import.meta.dirname, 'locales')
  const localeFiles = readdirSync(localeDirectory)
    .filter(file => file.endsWith('.json'))
    .sort()
  const sourceCatalog = source as Record<string, string>
  const sourceKeys = Object.keys(sourceCatalog).sort()
  const placeholders = (value: string) => [...value.matchAll(/\{p\d+\}/g)].map(match => match[0]).sort()

  for (const file of localeFiles) {
    const catalog = JSON.parse(readFileSync(join(localeDirectory, file), 'utf8')) as Record<string, string>
    expect(Object.keys(catalog).sort(), file).toEqual(sourceKeys)
    for (const key of sourceKeys) {
      expect(placeholders(catalog[key]!), `${file}: ${key}`).toEqual(placeholders(sourceCatalog[key]!))
    }
  }
})

it('includes literal translation calls, including conditional labels, in the source catalog', () => {
  const missing = new Set<string>()
  function argumentKeys(node: ts.Node): string[] {
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return [node.text]
    if (ts.isConditionalExpression(node)) return [...argumentKeys(node.whenTrue), ...argumentKeys(node.whenFalse)]
    if (ts.isParenthesizedExpression(node)) return argumentKeys(node.expression)
    return []
  }
  function scan(code: string, file: string) {
    const ast = ts.createSourceFile(file, code, ts.ScriptTarget.Latest, true)
    function walk(node: ts.Node) {
      if (ts.isCallExpression(node) && ['t', 'msg', 'message'].includes(node.expression.getText(ast)) && node.arguments[0]) {
        for (const key of argumentKeys(node.arguments[0])) {
          if (/[A-Za-z]/.test(key) && !Object.hasOwn(source, key)) missing.add(`${file}: ${key}`)
        }
      }
      ts.forEachChild(node, walk)
    }
    walk(ast)
  }
  const root = join(import.meta.dirname)
  for (const file of readdirSync(root, { recursive: true }) as string[]) {
    if (file.endsWith('.test.ts') || !/\.(vue|ts)$/.test(file)) continue
    const code = readFileSync(join(root, file), 'utf8')
    if (!file.endsWith('.vue')) { scan(code, file); continue }
    const { descriptor } = parse(code)
    if (descriptor.scriptSetup) scan(descriptor.scriptSetup.content, file)
    if (descriptor.script) scan(descriptor.script.content, file)
    function walkTemplate(node: any) {
      if (node.type === 5) scan(node.content.content, file)
      for (const prop of node.props ?? []) if (prop.type === 7 && prop.exp) scan(prop.exp.content, file)
      for (const child of node.children ?? []) walkTemplate(child)
    }
    if (descriptor.template?.ast) walkTemplate(descriptor.template.ast)
  }
  expect([...missing].sort()).toEqual([])
})
