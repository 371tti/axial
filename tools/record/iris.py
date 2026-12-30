def play(actor):
    key, wait = actor.key, actor.wait

    def replace_number(at, line, value):
        wait(at)
        actor.type(line, interval=.10)
        key('Shift', 'G')
        wait(at + .36)
        key('Shift', '4')
        wait(at + .53)
        key('B')
        wait(at + .69)
        key('V')
        key('E')
        wait(at + 1.40)
        key('C')
        wait(at + 1.54)
        actor.type(value, interval=.21)
        wait(at + 2.28)
        key('Escape')

    wait(.08)
    actor.move(605, 115, 350)
    replace_number(.55, '3', '24')

    wait(3.12)
    actor.move(503, 590, 570)
    replace_number(3.95, '17', '380')

    wait(6.52)
    actor.move(373, 913, 530)
    wait(7.28)
    key('Shift', 'Semicolon')
    wait(7.51)
    key('W')
    wait(7.96)
    key('Enter')
    wait(8.46)
    actor.move(565, 593, 645)
