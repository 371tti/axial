from damage import start, test


def warmup(axial):
    start(axial, [[32 + x * 320, 32 + y * 180, 24, 24] for y in range(4) for x in range(4)])
