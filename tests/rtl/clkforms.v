// Clocks and resets in other forms: a falling edge, a clock made by logic, a register as a
// clock, an asynchronous reset made by logic
// falling-edge clock, a clock made by logic, a clock that is a register, an asynchronous reset made by logic
module clkforms(input clk, input g, input r1, input r2, input d, output reg n, output reg gq, output reg div, output reg rq);
  always @(negedge clk) n <= d;
  wire gclk = clk & g;
  always @(posedge gclk) gq <= d;
  reg t;
  always @(posedge clk) t <= ~t;
  always @(posedge t) div <= ~div;
  wire rst = r1 & r2;
  always @(posedge clk or posedge rst) if (rst) rq <= 1'b0; else rq <= d;
endmodule
