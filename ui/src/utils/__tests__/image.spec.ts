import { describe, expect, it } from 'vitest'
import { srcsetFor } from '../image'

describe('srcsetFor', () => {
  it('builds medium and original candidates for uploaded images', () => {
    expect(srcsetFor('https://cdn.example.com/uploads/photo.jpg')).toBe(
      'https://cdn.example.com/uploads/photo-medium.jpg 960w, https://cdn.example.com/uploads/photo.jpg 2560w',
    )
  })

  it('returns undefined for variants, external images, and empty values', () => {
    expect(srcsetFor('/uploads/photo-thumb.png')).toBeUndefined()
    expect(srcsetFor('/uploads/photo-medium.png')).toBeUndefined()
    expect(srcsetFor('https://other.example/photo.jpg')).toBeUndefined()
    expect(srcsetFor(null)).toBeUndefined()
  })
})
