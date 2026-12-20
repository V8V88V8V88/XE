def count_primes(limit):
    marks = [True] * (limit + 1)
    marks[0] = False
    marks[1] = False
    i = 2
    while i * i <= limit:
        if marks[i]:
            j = i * i
            while j <= limit:
                marks[j] = False
                j += i
        i += 1
    count = 0
    for mark in marks:
        if mark:
            count += 1
    return count

print(count_primes(10000000))
