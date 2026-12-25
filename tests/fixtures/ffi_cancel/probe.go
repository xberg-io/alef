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

func figure(value *sample.Figure, err error) string {
	if err != nil {
		return err.Error()
	}
	switch shape := (*value).(type) {
	case sample.FigureDot:
		return "dot"
	case sample.FigureLine:
		return fmt.Sprintf("line %d", shape.Length)
	default:
		return fmt.Sprintf("unexpected %T", shape)
	}
}

func pace(value *sample.Pace, err error) string {
	if err != nil {
		return err.Error()
	}
	if value == nil {
		return "none"
	}
	return string(*value)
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
	unknown := sample.Pace("medium")
	check(number(sample.FreePace(&unknown)), `invalid Pace "medium"`)

	on, off := true, false
	check(number(sample.FreeFlag(nil)), "9")
	check(number(sample.FreeFlag(&off)), "0")
	check(number(sample.FreeFlag(&on)), "1")

	var line sample.Figure = sample.FigureLine{Length: 5}
	check(number(sample.FreeMeasure(nil)), "0")
	check(number(sample.FreeMeasure(&line)), "105")
	check(figure(sample.FreeEcho(line)), "line 5")
	check(figure(sample.FreeEcho(sample.FigureDot{})), "dot")
	check(number(timer.Measure(line)), "105")
	check(pace(sample.FreeKeep(nil)), "none")
	check(pace(sample.FreeKeep(&fast)), "Fast")
	check(pace(timer.Pace(sample.PaceSlow)), "Slow")
	check(pace(sample.TimerPreset(sample.PaceFast)), "Fast")
	check(number(sample.TimerRate(nil)), "0")
	check(number(sample.TimerRate(&fast)), "2")
	var level sample.Gauge = sample.GaugeLevel{Mark: 5}
	check(number(sample.FreeGauge(level)), "105")
	check(number(sample.FreeGauge(sample.GaugeBlank{})), "1")
	marked := sample.ClockMarked(7)
	defer marked.Free()
	check(fmt.Sprint(marked.Mark()), "7")
	opened, err := sample.ClockOpen(8)
	if err != nil {
		check(err.Error(), "")
	}
	defer opened.Free()
	check(fmt.Sprint(opened.Mark()), "8")
	fmt.Printf("absent arguments: %d checks passed\n", checks)
}
