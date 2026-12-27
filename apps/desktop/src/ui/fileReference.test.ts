import { describe, expect, it } from 'vitest'
import { fileReferenceText, splitFileReferences } from './fileReference'
import { isLongMessage } from './FoldedText'

const file = (fileName: string, sizeBytes: number) => ({ fileName, path: `/home/me/${fileName}`, sizeBytes })

describe('files named in a message', () => {
  it('come back out of the text, each with its own chip', () => {
    const text = ['Compare these.', fileReferenceText(file('a.csv', 900)), fileReferenceText(file('b (2).pdf', 2_500_000))].join('\n\n')
    const split = splitFileReferences(text)
    expect(split.body).toBe('Compare these.')
    expect(split.files).toEqual([{ fileName: 'a.csv', path: '/home/me/a.csv', size: '900 B' }, { fileName: 'b (2).pdf', path: '/home/me/b (2).pdf', size: '2.4 MB' }])
    expect(splitFileReferences('No files here.')).toEqual({ body: 'No files here.', files: [] })
  })
})

describe('a long message', () => {
  it('is one with many lines or many characters', () => {
    expect(isLongMessage('A short question?')).toBe(false)
    expect(isLongMessage(Array(24).fill('line').join('\n'))).toBe(false)
    expect(isLongMessage(Array(25).fill('line').join('\n'))).toBe(true)
    expect(isLongMessage('x'.repeat(2401))).toBe(true)
  })
})
