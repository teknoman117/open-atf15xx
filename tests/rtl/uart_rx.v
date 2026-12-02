// Mixed design: UART receiver with 16x oversampling. Input synchroniser, a sample counter, a
// bit counter, a shift register, a framing check and a data-valid strobe.
module uart_rx(input clk, input rst, input rxd, input tick16, output reg [7:0] d, output reg valid, output reg ferr);
  reg [1:0] sync;
  reg [3:0] sub;
  reg [3:0] n;
  reg [7:0] sh;
  reg run;
  always @(posedge clk)
    if (rst) begin sync <= 2'b11; sub <= 0; n <= 0; sh <= 0; run <= 0; valid <= 0; ferr <= 0; d <= 0; end
    else begin
      sync <= {sync[0], rxd};
      valid <= 0;
      if (tick16) begin
        if (!run) begin
          if (!sync[1]) begin run <= 1; sub <= 4'd8; n <= 0; end
        end else begin
          sub <= sub + 4'd1;
          if (sub == 4'd15) begin
            n <= n + 4'd1;
            if (n == 4'd9) begin run <= 0; d <= sh; valid <= sync[1]; ferr <= !sync[1]; end
            else if (n != 4'd0) sh <= {sync[1], sh[7:1]};
          end
        end
      end
    end
endmodule
