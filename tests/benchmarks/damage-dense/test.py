from damage import start, test


def warmup(axial):
    start(axial, [[32 + x * 26, 32 + y * 26, 24, 24] for y in range(8) for x in range(8)])
