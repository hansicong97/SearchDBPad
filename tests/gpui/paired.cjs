'use strict'

// Balanced order: each build precedes every other build once within a block.
module.exports = [
  'stock7', 'stock8', 'parallel8', 'parallel7',
  'stock8', 'parallel7', 'stock7', 'parallel8',
  'parallel7', 'parallel8', 'stock8', 'stock7',
  'parallel8', 'stock7', 'parallel7', 'stock8'
]
