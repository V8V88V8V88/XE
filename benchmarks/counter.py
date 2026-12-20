count = 0
total = 0

def record(value):
    global count, total
    count += 1
    total += value % 7

for i in range(20000000):
    record(i)
print(count, total)
