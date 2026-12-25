package main

import (
	"fmt"
	"os"

	sample "samplecore"
)

var checks = 0

func check(actual, expected string) {
	if actual != expected {
		fmt.Printf("check %d: expected %s, got %s\n", checks+1, expected, actual)
		os.Exit(1)
	}
	checks++
}

func show(value *uint64, err error) string {
	if err != nil {
		return err.Error()
	}
	if value == nil {
		return "none"
	}
	return fmt.Sprint(*value)
}

func number[T any](value T, err error) string {
	if err != nil {
		return err.Error()
	}
	return fmt.Sprint(value)
}

func main() {
	zero, five := uint64(0), uint64(5)
	check(show(sample.FreeSpan(nil)), "none")
	check(show(sample.FreeSpan(&zero)), "0")
	check(show(sample.FreeSpan(&five)), "5")
	check(number(sample.FreeLength(7)), "7")
	timer := sample.TimerNew()
	defer timer.Free()
	check(show(timer.Span(nil)), "none")
	check(show(timer.Span(&zero)), "0")
	fast := sample.PaceFast
	check(number(sample.FreePace(nil)), "0")
	check(number(sample.FreePace(&fast)), "2")
	fmt.Printf("absent arguments: %d checks passed\n", checks)
}
