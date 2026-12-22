// Compare decimal digits and exponent without expanding exponents or
// interpreting the original digits as a floating point value. For example,
// 1.100e1 and 11 have the same value, while 1.0000000000000001 and 1 do not.
function decimalKey(token: string): string {
  const [mantissa, power = '0'] = token.replace(/^-/, '').toLowerCase().split('e')
  const [whole, fraction = ''] = mantissa.split('.')
  const digits = (whole + fraction).replace(/^0+/, '')
  if (!digits) return '0'
  const significant = digits.replace(/0+$/, '')
  return significant + 'e' + (Number(power) - fraction.length + digits.length - significant.length)
}

/** Call after syntax validation. Exclude quoted IDs and escaped JSON strings.
 * Refuse integers outside the safe range and lossy decimal round trips. */
export function hasUnsafeJsonNumber(text: string): boolean {
  const tokens = /"(?:\\.|[^"\\])*"|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g
  for (const [token] of text.matchAll(tokens)) {
    if (token[0] === '"') continue
    const value = Number(token)
    if (!Number.isFinite(value) || (Number.isInteger(value) && !Number.isSafeInteger(value))) return true
    if (token !== String(value) && decimalKey(token) !== decimalKey(String(value))) return true
  }
  return false
}
