; Abstract explicit head/tail/count refinement, not RTL equivalence.
(set-logic QF_AUFLIA)
(set-option :timeout 10000)
(declare-const h Int)
(declare-const t Int)
(declare-const n Int)
(declare-const rst Bool)
(declare-const ready Bool)
(declare-const valid Bool)
(declare-const data Int)
(declare-const mem (Array Int Int))
(declare-const i Int)
; capacity 1
(push)
(assert (and (<= 0 h) (< h 1) (<= 0 t) (< t 1) (<= 0 n) (<= n 1) (= t (mod (+ h n) 1))))
(define-fun pop () Bool (and (not rst) ready (> n 0)))
(define-fun put () Bool (and (not rst) valid (or (< n 1) pop)))
(define-fun hn () Int (ite rst 0 (ite pop (ite (= h 0) 0 (+ h 1)) h)))
(define-fun tn () Int (ite rst 0 (ite put (ite (= t 0) 0 (+ t 1)) t)))
(define-fun nn () Int (ite rst 0 (+ n (ite put 1 0) (ite pop (- 1) 0))))
(define-fun mn () (Array Int Int) (ite put (store mem t data) mem))
; Bounds and explicit tail relation are inductive, even through reset.
(push) (assert (not (and (<= 0 hn) (< hn 1) (<= 0 tn) (< tn 1) (<= 0 nn) (<= nn 1)))) (check-sat) (pop)
(push) (assert (distinct tn (mod (+ hn nn) 1))) (check-sat) (pop)
; Reset suppresses both transfers and establishes empty cursor state.
(push) (assert rst) (assert (or pop put (distinct hn 0) (distinct tn 0) (distinct nn 0) (distinct mn mem))) (check-sat) (pop)
; Retained occupied elements preserve data.
(push) (assert (not rst)) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 1)) (select mem (mod (+ h i (ite pop 1 0)) 1)))) (check-sat) (pop)
; New payload becomes logical last element, including after wrap/full exchange.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 1)) data)) (check-sat) (pop)
; Stalled valid output remains stable while not reset.
(push) (assert (and (not rst) (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; Negative control: full queue erroneously allows enqueue without dequeue.
(push) (assert (and (not rst) (= n 1) valid (not ready))) (assert (> (+ n 1) 1)) (check-sat) (pop)
(pop)
; capacity 2
(push)
(assert (and (<= 0 h) (< h 2) (<= 0 t) (< t 2) (<= 0 n) (<= n 2) (= t (mod (+ h n) 2))))
(define-fun pop () Bool (and (not rst) ready (> n 0)))
(define-fun put () Bool (and (not rst) valid (or (< n 2) pop)))
(define-fun hn () Int (ite rst 0 (ite pop (ite (= h 1) 0 (+ h 1)) h)))
(define-fun tn () Int (ite rst 0 (ite put (ite (= t 1) 0 (+ t 1)) t)))
(define-fun nn () Int (ite rst 0 (+ n (ite put 1 0) (ite pop (- 1) 0))))
(define-fun mn () (Array Int Int) (ite put (store mem t data) mem))
; Bounds and explicit tail relation are inductive, even through reset.
(push) (assert (not (and (<= 0 hn) (< hn 2) (<= 0 tn) (< tn 2) (<= 0 nn) (<= nn 2)))) (check-sat) (pop)
(push) (assert (distinct tn (mod (+ hn nn) 2))) (check-sat) (pop)
; Reset suppresses both transfers and establishes empty cursor state.
(push) (assert rst) (assert (or pop put (distinct hn 0) (distinct tn 0) (distinct nn 0) (distinct mn mem))) (check-sat) (pop)
; Retained occupied elements preserve data.
(push) (assert (not rst)) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 2)) (select mem (mod (+ h i (ite pop 1 0)) 2)))) (check-sat) (pop)
; New payload becomes logical last element, including after wrap/full exchange.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 2)) data)) (check-sat) (pop)
; Stalled valid output remains stable while not reset.
(push) (assert (and (not rst) (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; Negative control: full queue erroneously allows enqueue without dequeue.
(push) (assert (and (not rst) (= n 2) valid (not ready))) (assert (> (+ n 1) 2)) (check-sat) (pop)
(pop)
; capacity 3
(push)
(assert (and (<= 0 h) (< h 3) (<= 0 t) (< t 3) (<= 0 n) (<= n 3) (= t (mod (+ h n) 3))))
(define-fun pop () Bool (and (not rst) ready (> n 0)))
(define-fun put () Bool (and (not rst) valid (or (< n 3) pop)))
(define-fun hn () Int (ite rst 0 (ite pop (ite (= h 2) 0 (+ h 1)) h)))
(define-fun tn () Int (ite rst 0 (ite put (ite (= t 2) 0 (+ t 1)) t)))
(define-fun nn () Int (ite rst 0 (+ n (ite put 1 0) (ite pop (- 1) 0))))
(define-fun mn () (Array Int Int) (ite put (store mem t data) mem))
; Bounds and explicit tail relation are inductive, even through reset.
(push) (assert (not (and (<= 0 hn) (< hn 3) (<= 0 tn) (< tn 3) (<= 0 nn) (<= nn 3)))) (check-sat) (pop)
(push) (assert (distinct tn (mod (+ hn nn) 3))) (check-sat) (pop)
; Reset suppresses both transfers and establishes empty cursor state.
(push) (assert rst) (assert (or pop put (distinct hn 0) (distinct tn 0) (distinct nn 0) (distinct mn mem))) (check-sat) (pop)
; Retained occupied elements preserve data.
(push) (assert (not rst)) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 3)) (select mem (mod (+ h i (ite pop 1 0)) 3)))) (check-sat) (pop)
; New payload becomes logical last element, including after wrap/full exchange.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 3)) data)) (check-sat) (pop)
; Stalled valid output remains stable while not reset.
(push) (assert (and (not rst) (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; Negative control: full queue erroneously allows enqueue without dequeue.
(push) (assert (and (not rst) (= n 3) valid (not ready))) (assert (> (+ n 1) 3)) (check-sat) (pop)
(pop)
; capacity 4
(push)
(assert (and (<= 0 h) (< h 4) (<= 0 t) (< t 4) (<= 0 n) (<= n 4) (= t (mod (+ h n) 4))))
(define-fun pop () Bool (and (not rst) ready (> n 0)))
(define-fun put () Bool (and (not rst) valid (or (< n 4) pop)))
(define-fun hn () Int (ite rst 0 (ite pop (ite (= h 3) 0 (+ h 1)) h)))
(define-fun tn () Int (ite rst 0 (ite put (ite (= t 3) 0 (+ t 1)) t)))
(define-fun nn () Int (ite rst 0 (+ n (ite put 1 0) (ite pop (- 1) 0))))
(define-fun mn () (Array Int Int) (ite put (store mem t data) mem))
; Bounds and explicit tail relation are inductive, even through reset.
(push) (assert (not (and (<= 0 hn) (< hn 4) (<= 0 tn) (< tn 4) (<= 0 nn) (<= nn 4)))) (check-sat) (pop)
(push) (assert (distinct tn (mod (+ hn nn) 4))) (check-sat) (pop)
; Reset suppresses both transfers and establishes empty cursor state.
(push) (assert rst) (assert (or pop put (distinct hn 0) (distinct tn 0) (distinct nn 0) (distinct mn mem))) (check-sat) (pop)
; Retained occupied elements preserve data.
(push) (assert (not rst)) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 4)) (select mem (mod (+ h i (ite pop 1 0)) 4)))) (check-sat) (pop)
; New payload becomes logical last element, including after wrap/full exchange.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 4)) data)) (check-sat) (pop)
; Stalled valid output remains stable while not reset.
(push) (assert (and (not rst) (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; Negative control: full queue erroneously allows enqueue without dequeue.
(push) (assert (and (not rst) (= n 4) valid (not ready))) (assert (> (+ n 1) 4)) (check-sat) (pop)
(pop)
; capacity 8
(push)
(assert (and (<= 0 h) (< h 8) (<= 0 t) (< t 8) (<= 0 n) (<= n 8) (= t (mod (+ h n) 8))))
(define-fun pop () Bool (and (not rst) ready (> n 0)))
(define-fun put () Bool (and (not rst) valid (or (< n 8) pop)))
(define-fun hn () Int (ite rst 0 (ite pop (ite (= h 7) 0 (+ h 1)) h)))
(define-fun tn () Int (ite rst 0 (ite put (ite (= t 7) 0 (+ t 1)) t)))
(define-fun nn () Int (ite rst 0 (+ n (ite put 1 0) (ite pop (- 1) 0))))
(define-fun mn () (Array Int Int) (ite put (store mem t data) mem))
; Bounds and explicit tail relation are inductive, even through reset.
(push) (assert (not (and (<= 0 hn) (< hn 8) (<= 0 tn) (< tn 8) (<= 0 nn) (<= nn 8)))) (check-sat) (pop)
(push) (assert (distinct tn (mod (+ hn nn) 8))) (check-sat) (pop)
; Reset suppresses both transfers and establishes empty cursor state.
(push) (assert rst) (assert (or pop put (distinct hn 0) (distinct tn 0) (distinct nn 0) (distinct mn mem))) (check-sat) (pop)
; Retained occupied elements preserve data.
(push) (assert (not rst)) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 8)) (select mem (mod (+ h i (ite pop 1 0)) 8)))) (check-sat) (pop)
; New payload becomes logical last element, including after wrap/full exchange.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 8)) data)) (check-sat) (pop)
; Stalled valid output remains stable while not reset.
(push) (assert (and (not rst) (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; Negative control: full queue erroneously allows enqueue without dequeue.
(push) (assert (and (not rst) (= n 8) valid (not ready))) (assert (> (+ n 1) 8)) (check-sat) (pop)
(pop)
; capacity 16
(push)
(assert (and (<= 0 h) (< h 16) (<= 0 t) (< t 16) (<= 0 n) (<= n 16) (= t (mod (+ h n) 16))))
(define-fun pop () Bool (and (not rst) ready (> n 0)))
(define-fun put () Bool (and (not rst) valid (or (< n 16) pop)))
(define-fun hn () Int (ite rst 0 (ite pop (ite (= h 15) 0 (+ h 1)) h)))
(define-fun tn () Int (ite rst 0 (ite put (ite (= t 15) 0 (+ t 1)) t)))
(define-fun nn () Int (ite rst 0 (+ n (ite put 1 0) (ite pop (- 1) 0))))
(define-fun mn () (Array Int Int) (ite put (store mem t data) mem))
; Bounds and explicit tail relation are inductive, even through reset.
(push) (assert (not (and (<= 0 hn) (< hn 16) (<= 0 tn) (< tn 16) (<= 0 nn) (<= nn 16)))) (check-sat) (pop)
(push) (assert (distinct tn (mod (+ hn nn) 16))) (check-sat) (pop)
; Reset suppresses both transfers and establishes empty cursor state.
(push) (assert rst) (assert (or pop put (distinct hn 0) (distinct tn 0) (distinct nn 0) (distinct mn mem))) (check-sat) (pop)
; Retained occupied elements preserve data.
(push) (assert (not rst)) (assert (and (<= 0 i) (< i (- n (ite pop 1 0)))))
(assert (distinct (select mn (mod (+ hn i) 16)) (select mem (mod (+ h i (ite pop 1 0)) 16)))) (check-sat) (pop)
; New payload becomes logical last element, including after wrap/full exchange.
(push) (assert put) (assert (distinct (select mn (mod (+ hn nn (- 1)) 16)) data)) (check-sat) (pop)
; Stalled valid output remains stable while not reset.
(push) (assert (and (not rst) (> n 0) (not ready))) (assert (or (= nn 0) (distinct (select mn hn) (select mem h)))) (check-sat) (pop)
; Negative control: full queue erroneously allows enqueue without dequeue.
(push) (assert (and (not rst) (= n 16) valid (not ready))) (assert (> (+ n 1) 16)) (check-sat) (pop)
(pop)
(exit)
