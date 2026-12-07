export type Ipv4ValidationError = 'invalid' | 'not-unicast'

export function validateUnicastIpv4(address: string): Ipv4ValidationError | null {
  const parts = address.trim().split('.')
  if (parts.length !== 4 || parts.some((part) => !/^\d{1,3}$/.test(part) || Number(part) > 255)) {
    return 'invalid'
  }

  const [first, second, third, fourth] = parts.map(Number)
  const unspecified = first === 0 && second === 0 && third === 0 && fourth === 0
  const multicast = first >= 224 && first <= 239
  const broadcast = first === 255 && second === 255 && third === 255 && fourth === 255
  return unspecified || multicast || broadcast ? 'not-unicast' : null
}
