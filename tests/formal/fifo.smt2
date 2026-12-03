; Abstract synchronous FIFO, single enqueue/dequeue, no combinational fallthrough.
(set-logic QF_AUFLIA)
(set-option :timeout 10000)
(declare-const h Int)
(declare-const n Int)
(declare-const ready Bool)
(declare-const valid Bool)
(declare-const input Int)
(declare-const mem (Array Int Int))
(declare-const i Int)
; capacity 1
(push)
(assert (and (<= 0 h) (< h 1) (<= 0 n) (<= n 1)))
(define-fun pop () Bool (and ready (> n 0)))
(define-fun put () Bool (and valid (or (< n 1) pop)))
(define-fun tail () Int (mod (+ h n) 1))
(define-fun hn () Int (ite pop (mod (+ h 1) 1) h))
(define-fun nn () Int (+ n (ite put 1 0) (ite pop (- 1) 0)))
(define-fun mn () (Array Int Int) (ite put (store mem tail input) mem))
; Occupancy and cursor stay in range.
(push) (assert (not (and (<= 0 hn) (< hn 1) (<= 0 nn) (<= nn 1)))) (check-sat) (pop)
; A retained logical element has the same value at the shifted index.
(push) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 1)) (select mem (mod (+ h i (ite pop 1 0)) 1)))) (check-sat) (pop)
; Accepted input appears at the final occupied slot.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 1)) input)) (check-sat) (pop)
; A stalled output remains valid and stable, even when appending.
(push) (assert (and (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; A full FIFO without dequeue cannot accept; an empty FIFO cannot dequeue.
(push) (assert (or (and (= n 1) (not ready) put) (and (= n 0) pop))) (check-sat) (pop)
; No-transfer cycles preserve state.
(push) (assert (not put)) (assert (not pop)) (assert (or (distinct hn h) (distinct nn n) (distinct mn mem))) (check-sat) (pop)
; Control: accepting into a full stalled FIFO can overflow occupancy.
(push) (assert (= n 1)) (assert valid) (assert (not ready)) (assert (> (+ n 1) 1)) (check-sat) (pop)
(pop)
; capacity 2
(push)
(assert (and (<= 0 h) (< h 2) (<= 0 n) (<= n 2)))
(define-fun pop () Bool (and ready (> n 0)))
(define-fun put () Bool (and valid (or (< n 2) pop)))
(define-fun tail () Int (mod (+ h n) 2))
(define-fun hn () Int (ite pop (mod (+ h 1) 2) h))
(define-fun nn () Int (+ n (ite put 1 0) (ite pop (- 1) 0)))
(define-fun mn () (Array Int Int) (ite put (store mem tail input) mem))
; Occupancy and cursor stay in range.
(push) (assert (not (and (<= 0 hn) (< hn 2) (<= 0 nn) (<= nn 2)))) (check-sat) (pop)
; A retained logical element has the same value at the shifted index.
(push) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 2)) (select mem (mod (+ h i (ite pop 1 0)) 2)))) (check-sat) (pop)
; Accepted input appears at the final occupied slot.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 2)) input)) (check-sat) (pop)
; A stalled output remains valid and stable, even when appending.
(push) (assert (and (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; A full FIFO without dequeue cannot accept; an empty FIFO cannot dequeue.
(push) (assert (or (and (= n 2) (not ready) put) (and (= n 0) pop))) (check-sat) (pop)
; No-transfer cycles preserve state.
(push) (assert (not put)) (assert (not pop)) (assert (or (distinct hn h) (distinct nn n) (distinct mn mem))) (check-sat) (pop)
; Control: accepting into a full stalled FIFO can overflow occupancy.
(push) (assert (= n 2)) (assert valid) (assert (not ready)) (assert (> (+ n 1) 2)) (check-sat) (pop)
(pop)
; capacity 3
(push)
(assert (and (<= 0 h) (< h 3) (<= 0 n) (<= n 3)))
(define-fun pop () Bool (and ready (> n 0)))
(define-fun put () Bool (and valid (or (< n 3) pop)))
(define-fun tail () Int (mod (+ h n) 3))
(define-fun hn () Int (ite pop (mod (+ h 1) 3) h))
(define-fun nn () Int (+ n (ite put 1 0) (ite pop (- 1) 0)))
(define-fun mn () (Array Int Int) (ite put (store mem tail input) mem))
; Occupancy and cursor stay in range.
(push) (assert (not (and (<= 0 hn) (< hn 3) (<= 0 nn) (<= nn 3)))) (check-sat) (pop)
; A retained logical element has the same value at the shifted index.
(push) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 3)) (select mem (mod (+ h i (ite pop 1 0)) 3)))) (check-sat) (pop)
; Accepted input appears at the final occupied slot.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 3)) input)) (check-sat) (pop)
; A stalled output remains valid and stable, even when appending.
(push) (assert (and (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; A full FIFO without dequeue cannot accept; an empty FIFO cannot dequeue.
(push) (assert (or (and (= n 3) (not ready) put) (and (= n 0) pop))) (check-sat) (pop)
; No-transfer cycles preserve state.
(push) (assert (not put)) (assert (not pop)) (assert (or (distinct hn h) (distinct nn n) (distinct mn mem))) (check-sat) (pop)
; Control: accepting into a full stalled FIFO can overflow occupancy.
(push) (assert (= n 3)) (assert valid) (assert (not ready)) (assert (> (+ n 1) 3)) (check-sat) (pop)
(pop)
; capacity 4
(push)
(assert (and (<= 0 h) (< h 4) (<= 0 n) (<= n 4)))
(define-fun pop () Bool (and ready (> n 0)))
(define-fun put () Bool (and valid (or (< n 4) pop)))
(define-fun tail () Int (mod (+ h n) 4))
(define-fun hn () Int (ite pop (mod (+ h 1) 4) h))
(define-fun nn () Int (+ n (ite put 1 0) (ite pop (- 1) 0)))
(define-fun mn () (Array Int Int) (ite put (store mem tail input) mem))
; Occupancy and cursor stay in range.
(push) (assert (not (and (<= 0 hn) (< hn 4) (<= 0 nn) (<= nn 4)))) (check-sat) (pop)
; A retained logical element has the same value at the shifted index.
(push) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 4)) (select mem (mod (+ h i (ite pop 1 0)) 4)))) (check-sat) (pop)
; Accepted input appears at the final occupied slot.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 4)) input)) (check-sat) (pop)
; A stalled output remains valid and stable, even when appending.
(push) (assert (and (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; A full FIFO without dequeue cannot accept; an empty FIFO cannot dequeue.
(push) (assert (or (and (= n 4) (not ready) put) (and (= n 0) pop))) (check-sat) (pop)
; No-transfer cycles preserve state.
(push) (assert (not put)) (assert (not pop)) (assert (or (distinct hn h) (distinct nn n) (distinct mn mem))) (check-sat) (pop)
; Control: accepting into a full stalled FIFO can overflow occupancy.
(push) (assert (= n 4)) (assert valid) (assert (not ready)) (assert (> (+ n 1) 4)) (check-sat) (pop)
(pop)
; capacity 8
(push)
(assert (and (<= 0 h) (< h 8) (<= 0 n) (<= n 8)))
(define-fun pop () Bool (and ready (> n 0)))
(define-fun put () Bool (and valid (or (< n 8) pop)))
(define-fun tail () Int (mod (+ h n) 8))
(define-fun hn () Int (ite pop (mod (+ h 1) 8) h))
(define-fun nn () Int (+ n (ite put 1 0) (ite pop (- 1) 0)))
(define-fun mn () (Array Int Int) (ite put (store mem tail input) mem))
; Occupancy and cursor stay in range.
(push) (assert (not (and (<= 0 hn) (< hn 8) (<= 0 nn) (<= nn 8)))) (check-sat) (pop)
; A retained logical element has the same value at the shifted index.
(push) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 8)) (select mem (mod (+ h i (ite pop 1 0)) 8)))) (check-sat) (pop)
; Accepted input appears at the final occupied slot.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 8)) input)) (check-sat) (pop)
; A stalled output remains valid and stable, even when appending.
(push) (assert (and (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; A full FIFO without dequeue cannot accept; an empty FIFO cannot dequeue.
(push) (assert (or (and (= n 8) (not ready) put) (and (= n 0) pop))) (check-sat) (pop)
; No-transfer cycles preserve state.
(push) (assert (not put)) (assert (not pop)) (assert (or (distinct hn h) (distinct nn n) (distinct mn mem))) (check-sat) (pop)
; Control: accepting into a full stalled FIFO can overflow occupancy.
(push) (assert (= n 8)) (assert valid) (assert (not ready)) (assert (> (+ n 1) 8)) (check-sat) (pop)
(pop)
; capacity 16
(push)
(assert (and (<= 0 h) (< h 16) (<= 0 n) (<= n 16)))
(define-fun pop () Bool (and ready (> n 0)))
(define-fun put () Bool (and valid (or (< n 16) pop)))
(define-fun tail () Int (mod (+ h n) 16))
(define-fun hn () Int (ite pop (mod (+ h 1) 16) h))
(define-fun nn () Int (+ n (ite put 1 0) (ite pop (- 1) 0)))
(define-fun mn () (Array Int Int) (ite put (store mem tail input) mem))
; Occupancy and cursor stay in range.
(push) (assert (not (and (<= 0 hn) (< hn 16) (<= 0 nn) (<= nn 16)))) (check-sat) (pop)
; A retained logical element has the same value at the shifted index.
(push) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 16)) (select mem (mod (+ h i (ite pop 1 0)) 16)))) (check-sat) (pop)
; Accepted input appears at the final occupied slot.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 16)) input)) (check-sat) (pop)
; A stalled output remains valid and stable, even when appending.
(push) (assert (and (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; A full FIFO without dequeue cannot accept; an empty FIFO cannot dequeue.
(push) (assert (or (and (= n 16) (not ready) put) (and (= n 0) pop))) (check-sat) (pop)
; No-transfer cycles preserve state.
(push) (assert (not put)) (assert (not pop)) (assert (or (distinct hn h) (distinct nn n) (distinct mn mem))) (check-sat) (pop)
; Control: accepting into a full stalled FIFO can overflow occupancy.
(push) (assert (= n 16)) (assert valid) (assert (not ready)) (assert (> (+ n 1) 16)) (check-sat) (pop)
(pop)
(exit)
