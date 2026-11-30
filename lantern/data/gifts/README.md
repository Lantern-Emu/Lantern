Official event gift databases, copied from PKHeX (https://github.com/kwsch/PKHeX,
GPL-3.0, PKHeX.Core/Resources/legality/mgdb):

- wc4.bin: Gen 4 Wonder Cards (PCD, 856 bytes each)
- pgf.bin: Gen 5 Wonder Cards (PGF, 204 bytes each), then one byte per card:
  low nibble = games (1 White, 2 Black, 4 White 2, 8 Black 2), high nibble = language
- wc6.bin / wc7.bin: 3DS Wonder Cards (264 bytes each)
- wc6full.bin / wc7full.bin: the same with a 0x208-byte header (byte 0 = games:
  X 1, Y 2, Alpha Sapphire 4, Omega Ruby 8 / Sun 1, Moon 2, Ultra Sun 4, Ultra Moon 8)
