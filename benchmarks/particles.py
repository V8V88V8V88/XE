class Particle:
    def __init__(self, x, y, vx, vy):
        self.x = x
        self.y = y
        self.vx = vx
        self.vy = vy

def simulate(count, steps):
    particles = [Particle(i % 1000, (i * 7) % 1000, i % 5 + 1, i % 3 - 1) for i in range(count)]
    for step in range(steps):
        for p in particles:
            p.x = p.x + p.vx
            p.y = p.y + p.vy
            if p.x < 0 or p.x > 1000:
                p.vx = -p.vx
            if p.y < 0 or p.y > 1000:
                p.vy = -p.vy
    total = 0
    for p in particles:
        total += p.x + p.y
    return total

print(simulate(10000, 300))
