from damage import start, test


def warmup(axial):
    start(axial, [[16, 8 + 44 * i, 1248, 20] for i in range(16)], cover_x=0, cycle=True)
