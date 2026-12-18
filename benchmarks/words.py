def count_words(n):
    words = ["apple", "pear", "plum", "fig", "kiwi", "lime", "date", "melon"]
    counts = {}
    for i in range(n):
        word = words[(i * 7 + i // 3) % 8]
        counts[word] = counts.get(word, 0) + 1
    return counts

counts = count_words(5000000)
for word in sorted(counts.keys()):
    print(word, counts[word])
